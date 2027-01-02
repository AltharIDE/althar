# A review of the native half

The crates only the native app has (`app`, `shell`, `client`, `store`, `contract`, `web`, `web-helper`, `web-view`, `terminal`), read whole on 24 December 2026 for faults and not for style, by a session that wrote none of them: what is lost as Althar is killed at each step that writes, two of the same thing at once, an answer that comes too late, what others send taken on trust, locks held over waits, queues with no end, `unsafe`, and errors nobody hears of. The shared half is reviewed apart.

Most were found by reading. The run's secret given to a page was also seen on the engine: the live test failed before the mend. Each mend has a test, but where it says none.

## Lost, or let out

| What was wrong | What the person met | Now |
| --- | --- | --- |
| The window's state (`window-state.json`: drafts, tabs, lanes) that couldn't be read for a moment was taken for a first launch: Electron's copy, as old as the move, was read again and written over it. One that was damaged was written over with nothing. | Every draft and tab since the move gone, without a word. | Tried again, then put beside as `….damaged-<when>`, said in main.log, and never taken for a first launch (`window/src/state/disk.rs`). |
| Electron's storage that couldn't be read at the first launch was never read again. | Drafts and tabs not moved, for good. | Tried at each launch until it is read, what was written here since kept over it. |
| A write of the state that failed (a full disk, a file another program holds) was dropped. | The last words typed gone at the next launch. | Kept, tried again, and said once in the log. Writes rest half a second between them, which is the most a crash loses. |
| `desktop.json` that couldn't be read was written anew with the one key changed. | Every other preference gone. | Left alone where it can't be read; put beside where it is damaged. So does Electron's main now. |
| Small files took their name before their bytes were on the disk: the state, `desktop.json`, and on Windows the key that opens every secret. | After a power cut, an empty file. | One way to write them, `althar_client::kept`. |
| A page beside a conversation could give its own navigation a run's secret, by `window.open` or `history.back()` to an address the person had typed. | A site they went on to could send the run on their worker a request, though not read its answer. | Only what Althar itself asked for carries it (`web-helper/src/schemes.rs`). |
| Trusting a worker's host key read `known_hosts` and wrote it anew. One that couldn't be read was replaced by one line. | Every host trusted before unknown again; with no `~/.ssh`, "Running" for ever. | Added to its end, and said where it can't be. So does Electron now. |

## Stops, or never starts

| What was wrong | What the person met | Now |
| --- | --- | --- |
| A server or proxy answering a code host's call with a status outside 200–599 threw in the runtime, which took it for the app gone. | Every agent stopped; Althar quit after four in a minute. | That call fails alone, at both ends of the pipe. |
| After Althar was killed, the next one found the profile held by the runtime still stopping, and said another Althar had it open. A runtime that hung as it stopped held it until ended by hand. | Nothing to close, and nothing to do. | It waits out the runtime an earlier Althar left (`runtime.pid` in the profile), and a runtime whose app has gone ends within 20 seconds. |
| Opening Althar while it quit was heard by the one quitting, and opened nothing; after five seconds of it, a second Althar opened with no lock on the profile. | Althar closed and didn't come back, or two wrote over each other. | The launch waits for the first to go, and takes its place. |
| A restart into an update that can't go in opens nothing | No, by reading electron-updater: it installs before it quits, and stays open where that fails | |
| One environment variable or argument that isn't Unicode ended Althar as it started. | No window, at each launch. | Left out, or read without that letter. |
| Trying again on a profile in use starts nothing once the runtime that said so has gone | Yes | `6e69c40bc` |

## Freezes, or grows without end

| What was wrong | Now |
| --- | --- |
| The window's thread wrote to the engine's helper itself: one reading nothing held the window, and couldn't be ended. | Written on a thread of its own, the pointer's moves waiting as one. |
| Screenshots and downloads held each frame painted until they were done: 4 MB each, many a second. | None is held. |
| A line that isn't UTF-8 from the speech process ended the hearing of it, and then dictation and quitting waited on it for ever. | Read by bytes, and ended before it is waited for. |
| A canvas's or a screenshot's page whose renderer crashed was waited for until its time ran out. | Said at once. |
| A page the engine never made couldn't be closed, and kept the helper up. | Closed. |
| Two asks at once for a page asleep opened two, one never closed. | One. |
| `/dev/shm` full ended Althar or the helper at the first frame. | The page is refused. |
| A call the runtime called off waited for ever on a server that said nothing; an `https://` proxy that never showed who it is, likewise. | A minute, and 20 seconds. |
| One letter with a million marks over it was shaped again at each draw; a link was looked for in a line however long. | Sixteen marks; a line too long isn't written out. |
| A text of more than 20,000 different words was spell-checked over and over. | Once. |

## Not heard, or not said

- A workspace elsewhere was never heard again, in notifications or the Dock's count, once its window was closed and opened again. It is now, on each connection made.
- Letting go of a workspace's connection left it open under what watched it: an `ssh` after its last window closed, and the relay after the account was turned off. It closes now.
- A read that failed while its screen was hidden stayed failed once the workspace was back.
- An agent's sign-in on a worker went deaf after one byte that isn't UTF-8.
- On Linux, notifications shown before the desktop's own server was up couldn't be clicked until Althar restarted.
- While finding in a terminal, the match chosen stayed where it was as its text moved up.
- A file manager that hangs no longer keeps Report a problem waiting.
- A certificate with a malformed date no longer panics whoever reads it.

## Mended with no test

- A worker's preview still opening as its window closes is closed (`app/src/previews.rs`).
- The engine's files are on the disk before the install is marked whole: only a power cut tells.
- On Windows, the keeper of a WSL distro ends with an Althar that crashed. Its test runs a stand-in on Unix: nobody has seen it with WSL.
- The key file on Windows and a Mac's reopening after an update that couldn't go in: read, never run there.
- What a worker's setup called off may still say is checked under the setup's lock.

## Tried on

At `59c939183` and the fixes after it: post-merge whole; the engine's live tests on Linux and Windows; the shell's tests, the app's move from Electron and its window's tests on all three systems; every spec on Linux and Windows, one of them (`diffColours`) after a field's limit lost elsewhere was put back. On a Mac, every spec but `diffColours`, which that run had from before its fix.

The package is made and opens on all three.

Windows showed one fault reading had not: a copied socket there keeps a time limit of its own.

## Mended after

- **A worker's preview whose page crashed** kept its last frame. Both apps say it stopped, in the words the page beside a conversation has, with Reload.
- **A terminal's repeat escape** (`CSI n b`) turned eight bytes into 65,535 letters on the window's thread. A letter is repeated to a row at most, as tmux has it.
- **A call called off while it connects** was still sent. It is asked once more, the last thing before it goes.
- **Quitting on a full disk** took ten seconds, waiting for room. One last try, and it goes.

- **An unpacked AppImage opened while it quits** (a Linux with no FUSE) would have started without its files, which go with the one quitting. It has them unpacked again, in both apps.
- **A runtime's last words, heard after its exit, or its first, before its start was told,** would have left Althar "opening" for ever, or
  starting a runtime again, in place of saying why its store or profile can't be opened. A test met it once, on 27 December. It is heard to its end
  before what follows is decided, and only once its start is told.

## Which Electron has too

Read in its code, but where it says otherwise. The commits are on this branch and go onto main as it stood on 25 December by cherry-pick, their tests passing there, with no conflict but the one count named.

| Fault | In Electron | For main |
| --- | --- | --- |
| Preferences that can't be read written over, and put in place before they are on the disk | Yes | `87ec17fff` |
| `known_hosts` written anew; a key that can't be kept leaves "Running" for ever | Yes | `9cec31772` |
| A worker's preview whose page crashed says nothing | Yes: a blank window | `10811f2c8` |
| Quitting on a full disk waits ten seconds | Yes, once it has the reserve | `de235a291`, after `cb2526dc5` and `1002dc987`; the count pinned in `errorSentences.test.ts` is 98 there |
| Trying again on a profile in use starts nothing once the runtime that said so has gone | Yes | `6e69c40bc` |
| Althar opened while it quits: heard by the one quitting, and nothing opens | Yes; never a second one, as Chromium keeps the lock. A runtime that ignored being told to stop also outlived it, holding the profile | `06a712f4a`, after `ca39b77b5` |
| A screenshot's or a canvas's page that crashes is waited for until its time runs out | Yes | `bb9ddeca8` |
| A terminal's repeats and marks without end hold the window | Yes, and worse: 15 bytes held it for as long as it was watched, 40 seconds | `65433fd78` |
| Two profiles share the updater's folder | Yes | None: electron-updater's own |
| A restart into an update that can't go in opens nothing | No, by reading electron-updater: it installs before it quits, and stays open where that fails | |
| The runtime left holding the profile after a crash | No: tried on Linux with a lead at work, it ends 51 ms after the app is killed. Not tried elsewhere | |
| A failed read on a hidden screen | No, by reading: a hidden screen listens to nothing, and asks again as it shows | |
| A file manager that hangs | No, by reading: Electron asks it and goes on | |
| Notifications before the desktop's server is up | Not looked into: Electron's own, and none is lost, only a click on it | |

The rest are native's alone. The window's state is Chromium's to keep, and so are its frames, its helper and `/dev/shm`; Node reads what isn't UTF-8 with a letter lost; Chromium makes the runtime's calls and checks the spelling; main has one thread, so two of a thing at once don't meet; and a page's own `window.open` and `history.back` are told from Althar's by who started them.

## Floods

What a program, an agent or a page can send that nobody means, given to each app's own parts: Electron's kit in Chromium, native's in its test window, built for release. Each figure is the longest the window's thread was held, in ms, before and after; native's with a frame as it is drawn after. Memory is said where it was the trouble. Native's records what it draws for the tests as well, so the app takes less.

| Sent | Electron before | Electron now | Native before | Native now |
|---|---|---|---|---|
| Terminal: insert or delete lines, scroll, tabs, two thousand million of each | for good | 73 | 5 | 5 |
| Terminal: 1 MB of colours asked for in one list | for good | 25 | 0 | 0 |
| Terminal: a title of 50 MB that never ends | 10 MB kept at most | the same | 50 MB kept, more as it goes on | 4 kB |
| Terminal: a link or title of 5 MB, sixel or kitty pictures, a line of 10 MB, a million empty lines | about 200, a first draw's own | the same | under 10 | under 10 |
| `- ` a thousand times, 2 kB | **the window crashed, each time its thread was opened** | 17 | 3 | 3 |
| Alerts in alerts, 300 deep | 4,100, and 1.5 GB | 220 | 28 | 28 |
| Ten thousand `>` | an error in place of the thread | 40 | 20 | 20 |
| Lists nested a thousand deep by their indents, 1 MB | the window crashed | 460 | over 25 s | 31, as written |
| A table of 3,000 short rows under 3,000 columns, 25 kB | over 40 s | 24, as written | 5,600, and 1.6 GB | 300, as written |
| A table of 10,000 cells | 81 | 68 | 2,600; 560 a frame | 255; 133 a frame |
| 50,000 `*` in a row | 9,000 | 28 | 14 | 14 |
| 20,000 items in a list | 490 | 440 | over 25 s | 250; 10 a frame |
| A fence never closed, 1 MB of code | 430 | 430 | over 25 s | 270; 26 a frame |
| One line of 1 MB in a fence | 330 | 310 | over 25 s | 490; 17 a frame |
| 1 MB of plain words in one paragraph | 130 | 140 | over 25 s | 560; 19 a frame |
| Half a million blank lines | 26 | 26 | over 25 s | 790 |
| 8,000 links in one paragraph | not measured | 735, on the slower computer | over 25 s | 1,560; **840 a frame** |
| 30,000 names in backticks in one paragraph | 240 | 220 | over 25 s | 1,860; **760 a frame** |
| A file's HTML: 900 cells each over 60 rows and columns | over 40 s | 14 | 116 | 116 |
| A mind map of 1,000 branches, 8 kB | over 40 s | its source, at once | in a process of its own, for 20 s at most | the same |
| A diff of two lines of 1 MB | 620 | 620 | 280; 170 a frame | 540; **320 a frame** |
| A file of 19,000 lines | 120 | 120 | 510; 19 a frame | 1,210; 34 a frame |
| JSON 100,000 deep, shown as a file | 22 | 22 | 24 | 24 |
| A picture that says it is 60,000 across | by reading: Chromium's own limit | | by reading: refused by its header, over 1 GB | |

Native's "now" was measured on a computer about half as fast as its "before", so what didn't change reads as slower: a diff's lines and a file's take the same with these changes and without on one computer, as do lists, tables, links and code of an ordinary size (sixty frames of each, eight times). Not mended: what is in bold, a hundred kilobytes and more of links or code in one paragraph and lines of a megabyte in a diff, which native lays out anew each frame; and in Electron what grows with its size alone. Not looked into: a file's name with line ends or marks of direction in it.

Two faults native's reader had whatever was sent went with these: markdown-rs looked for each edit among all before it (vendor patch 0214), and a long message that begins with a list moved by 3 px as it was scrolled.

## Left

- **Two profiles share the updater's folder**: one downloads at a time now, and the other takes what it brought. Still, one that finds
  a newer version than the other holds ready takes that away: the other stays as it is as it quits, and looks again when next open.
- **A call called off as its request goes out** is sent: nothing can call back what has left. One called off before is never sent, though its connection was made.

## The window and the kits

`window` and the `kit` crates, read the same day by a session that wrote part of the window and none of what it mended: by kind of fault, not whole. Each mend has a test that fails without it, but an aside's, whose words go through a function that has its own.

| What was wrong | What the person met | Now |
| --- | --- | --- |
| Selecting words with the pointer held past a conversation that had gone out of sight, squeezed by the window or a panel, looked for a place in it to scroll. | Althar ended. | It scrolls nothing. |
| An answer that didn't go through made its card afresh, without the words sent with it: what to do instead of what was denied, and what a stuck step's lead was told. | What they wrote gone. | The card has them again to send, and takes focus only where nothing has it. |
| Home's composer, and a project's for an aside, took back words that didn't go only where nothing had been written since. | The message gone, once another was begun. | Both are there, the one that came back after. |
| Instructions whose save was refused went back over what had been written since. | The later words gone. | The later ones stay, with why the save failed. |
| A project's run dragged in the list kept its place, not which it was. | One added or dropped meanwhile, another run moved, and was kept so. | It goes back, and nothing moves. |
| A file's diff is read again whenever an agent changes any file of the task, and the box a comment on its lines was being written in went with it. | The comment gone, half written, as often as the agent worked. | It follows its lines where they are now, stands over the file where they are gone, and is made of the lines it showed. Taken to other lines, it goes with its words. |
| An issue's or a review's draft being reworded closed its form as the save ended, whatever came of it. | The issue or the review rewritten, gone. | The form stays on what they wrote. |
| A project's note, or a goal, changed where it stands and refused went back as it was. | Their words gone. | It is open again on them, until said again or put back. |
| A field opened on words had its caret before them. | A gathered comment opened to change took what was typed in front. Only the native app. | The caret is after them. |
| Searching a PDF's pages took its places from the words in small letters, which a letter such as İ makes longer; and a command's option was cut by its name's length, not as typed. | Althar would end. Only the native app; only the gallery draws those pages. | Places are the words' own. |
| A name refused (a task's, a chat's, a project's, an account's, an automation's, the person's own) went back as it was, with why. | What they typed gone. | A field holds it still, or the next rename opens on it. |
| A stack of permissions started afresh, on the first that waits, where one answer didn't go through. | A note being written on another by then, gone. | The one refused waits again behind the card in front. |
| A comment being written on a file's lines went as another file was opened. | The comment gone. | Each file has its own, there on coming back to it, or to what the task changed. |
| A card of a task's thread is drawn only near the view, and only with the conversation. What was half done in it went as the person looked at the outputs or the graph, or scrolled far from it. | A question half answered, a note to a permission or a stuck step, an issue, a review or an automation's prompt half reworded, gone. | Each is as it was left, and takes no focus as it comes back. |
| A checkout's question, and the card of a step held for a usage limit, stayed folded as answered where the answer was refused. | The task waited on them still, and the card said it didn't. | It starts afresh, to be answered again. |
| Asking the lead from a task's outputs, to bring a branch's work in or settle a conflict, emptied the composer; so did asking it from a page that had stopped. | A message half written, gone. The first only in Electron, the second only in the native app, which also sent the pictures and comments gathered there. | What the person is writing stays, and only the ask goes. |
| The short forms under a task's Add, for a review, an issue, a page or a pull request, forgot what was typed as the task moved. | Ask did nothing. Only the native app. | It asks with what is in the field. |

Each was Electron's too, and is mended in both, but where its row says otherwise and for the first, which was only native.

Settings, Computers and the kits of the window's edge and its screens:

| What was wrong | What the person met | Now |
| --- | --- | --- |
| What a task's part asks before an action that loses something was kept by the action's place. | One added or gone meanwhile, another action asked, and done at the press. | It is asked of that action, and gone with it. |
| The task, branch, artifact or thing to run the arrows were on was kept by its place. | A list that changed as they pressed Enter opened another, or ran it. Electron did the same: mended there too. | It is the one Enter opens, wherever it is by then. |
| A name or handle in Your account was put back over what was being typed, where the account changed or the last one was refused. | What they typed gone. Electron did the same: mended there too. | It stays, and is kept as they leave the field. |
| A preset written in after Save closed as the save went through. | The later words gone. Electron did the same: mended there too. | It stays open, to be saved too. |
| A worker's sign-in, setup, update or Cancel refused late spoke for whichever came after it; so did why a branch was refused, and why a skill wasn't removed. | A sign-in called off back as failed, a setup under way gone from the dialog, a press taken back. Electron did the same: mended there too. | Each speaks for itself alone. |
| Any answer on the saved agent commands said the save under way was over. | Save could be pressed twice. Electron did the same: mended there too. | It is over at its own answer. |
| The welcome's scene, in a frame with no height left, was scaled below nothing. | It was drawn upside down. Electron did the same: mended there too. | It is drawn at no size. |
| A pattern a project names its branches by, typed over as the project changed or left unsaved, was put back or never kept. | What they typed gone. Electron kept it on leaving the field, but put it back too: mended there. | It stays, and is kept as they leave the field. |
| An agent added by hand, written in after Save, closed as that save went through. | The later words gone. Electron did the same: mended there too. | The form closes only as it was saved. |
| One of what a project runs, kept, closed whichever dialog was open by then. | What they wrote in that one gone. Electron did the same: mended there too. | It closes its own, and nothing opened after. |
| A command for a project's rules, refused once the field had let go of it. | The words gone. Electron did the same: mended there too. | They are in the field again, unless another was begun. |
| The cloud's answer to one change of the account went over a change made since; so did why it was refused. | A new handle shown, back to the old, then new again. Electron did the same: mended there too. | The last change's answer is the one shown. |
| The launch's mark, at once onto projects, asked for a frame each refresh until the window was ready. | Nothing seen, but the computer kept busy drawing a still mark. | It asks for none; a timer ends the wait. |

Read by kind of fault: `kit-chrome` and `kit-screens` searched whole for slices, unwraps, clamps, borrows held, frames asked for and what is kept between frames, and the parts that keep something read. In `window`, what Settings and Computers ask for, keep and do with an answer read whole; their views only where they ask or keep something. Read since, whole: `kit-setup`'s forms, the account's model, what a project's rules do with a late refusal, and the timings of the launch, the welcome and its turn, and Your workers, each against the web's: none differs. Not read: how any of them draws what it is given.

Read since, for the same faults: the kit's composer, outputs, chrome and screens, whole where they keep something between frames. A press is never made twice by two presses before a frame: the vendored GPUI draws a window that has changed before it hears the next.

The task's views and the project's conversation's were read after, whole, for the same faults.

A host or command for the sandbox's lists that was refused late lost its words, in both apps. It is in the field again, though the list was closed meanwhile, or next there once what has been typed since is done with.

Rules, automations, runs, a task's team, the pages beside a conversation and phones, their models read whole and their views where they ask or keep something:

| What was wrong | What the person met | Now |
| --- | --- | --- |
| Words typed in Run's branch picker before the remotes had answered were never searched. | "Searching" for ever, and an older pull request not found. Only the native app. | They are searched once the host says it has more than it listed. |
| A team saved while its plan was still being held went with the screen, where that was left before the hold answered. | What they picked never kept, and the task not started. Only the native app. | It goes whether or not the screen stays. |
| An automation's Turn on, Pause or Run now refused was said only where nothing of it was changed since, and a change's own answer let its buttons go meanwhile. | It showed as on or off, and wasn't. | It says why, and its buttons wait for its own answer. |
| An automation's prompt that was refused went back as it was. | What they wrote gone. | Edit begins from it. |
| Something to run being kept, its dialog closed, kept the next one busy, and its refusal was said there. | Another's refusal under what they were writing. | Its answer is the dialog's that asked alone. |
| The phones paired weren't read again where the workspace says to read all of it afresh, as after a long while away. | One paired or taken off elsewhere missing, or still there. | They are. |

All but the first two were Electron's too, and are mended in both. The pages and the rules' lists had none more.

## The changes, the board, home and a project

`kit-outputs`, `kit-board` and the window's board, home and project views, read on 25 December 2026 by the session that wrote much of them: by kind of fault, not whole. A comment being written on a line, which it found too, is in the table above. Each mend has a test, but where it says none.

| What was wrong | What the person met | Now |
| --- | --- | --- |
| What was written in a new chat while it started went with it, where it didn't start. | Those words gone. | They are in Home's composer, after the words it began with. |
| An aside that left Scratch by itself while the board was put away flew to a card nobody drew. | The conversation drawn every frame, for good. | It is over after 30 frames. |
| A thread knew whether its items were the same by their address, which another list can be made at once the first is gone. | Nobody was seen to meet it: a message taken back, or a view cleared, made a list for each draw, so what came next could have stayed undrawn. | It holds the address, and those lists are the same while they say the same. |
| A new aside that couldn't start, started again with its words, opened over whatever the person had gone to. | Taken from what they read. | It opens only where they still wait on it. |
| Pictures, files and comments beside a new aside's first words stayed behind for the coordinator, and nothing said so. | The words sent without what they were about. | They go with the words, or alone; where one can't go yet the composer keeps it all and says why. |
| Two settled tasks' pull requests closed at once shared one mark. | The first's row free to press again, and only the last's failure said. | Each row has its own. |
| Abandon, asked of a plan that hadn't begun, stayed open as it began. | Work abandoned by a question that doesn't say there is any. | The question goes. Its rule has a test, the screen's use of it none. |
| A row of Up next that left with its menu open or the pointer on it kept both. | Back in the line, its menu opened by itself. | It is a row like any other. |
| A change in two repositories of one name (`acme/api`, `other/api`) told them apart by it. | The second's files never shown alone; in the native app, a core at work while the pointer was on either. | Each is told by its pull request too. |
| An error dismissed over a project stayed so after it was mended. | The same failure later not said. | It is said again. |
| An answer refused or undone came back to a card that no longer heard its own words (the native app alone). | Enter did nothing, and what was typed there was not kept. | The card hears whichever field it shows. |
| A project's note refused before the next frame came back with the line break its Return had made (the native app alone). | A stray line in the field. | Each time it opens it has a field of its own. |

The chat that doesn't start, the retried aside, what goes beside its first words, the two closings, Abandon's question and the two repositories were Electron's too, and are mended in both.

`change_track`, `merge_needs`, `what_it_made` and `kit-board`'s cards were read whole after.

The core was GPUI's: two elements of one id shared what they were last told of the pointer, so with it over one each frame drew the next. Each has its own since patch 212, so no list keyed by a value does it; and what the segmented control, the select, the choices and the file chips draw has an id of its own though a value comes twice. Left: a path that shortens keeps its room by its id, so two of one id and of different rooms would still draw each other's; nothing is known to give it that.

## What is drawn in part, and what is kept

The renderer's kept frame, GPUI's and the kit's kept parts, the overlays, the composer, the drafts, comments and state moved from Electron, and about twenty of the newest commits, read on 25 December 2026 by a session that wrote none of it. Each mend has a test that failed before it.

| What was wrong | What the person met | Now |
| --- | --- | --- |
| A long message, list, code or table, drawn in part, gave a copy of all only what was drawn of it. | Copied without its middle, and nothing said so: 324 of 400 paragraphs in a test. | All of it is drawn for the copy. |
| The blocks of a long text were known by how many were drawn before them. | What was selected in it was other words as it scrolled. | Each is known by its place in the text. |
| A table took its name after its cells, so each row added made it another, measured afresh and shorter meanwhile. | A table of over 120 rows being written threw whoever read its middle up the page. | It is the same table, and as tall while it is measured. |
| The composer took its emptying, as its message went, for words put in from outside: a step to take back. | Undo brought the message back, to go twice. | Its history begins again there, as in Electron. |
| In a group that fades as one, an opaque box was taken to hide what is under it. | Nobody was seen to meet it: a change behind the box stayed undrawn. | It hides nothing in one (vendor patch 220). |

All are native's alone: by reading, not run, Electron's page draws and keeps these itself, and its composer has the rule.

## The windows, the finder and the lists

A second read the same day, of the menu, the select and the dialog, the shell's updates, quitting and windows, the finder, the board, part of Settings and the CSS engine's tree. Each mend has a test that failed before it, but for the window's, whose end-to-end spec was run only with the mend.

| What was wrong | What the person met | Now |
| --- | --- | --- |
| GPUI draws a window once as it opens, outside what catches a panic as it is drawn, so one there ended the opening and nobody was told. | Althar went on with no window, and by reading opened none again: a window that broke each time from its first frame never came to say that its screen stopped working. | It is caught there too (vendor patch 221), and the window opens again, then says so. |
| Try again, on the notice of a finder's action that failed, ran what was chosen last. | A Stop that failed late, after a Resume was chosen, resumed again. | It runs what failed. |
| The finder's rows, and those of the composer's commands, were known by their place. | A row that came in under a press, between down and up, was the one opened or picked: the finder reads again each second while it indexes. | They are known by what they are, as the web's keys have them. |
| Any button's press on an open select's field was taken for the one it shuts by, which the field hears only of the first. | Shut by a right press, the select didn't open at the next press. | Only the first button's is. |
| A searchable select opened again as it went kept its field, with what was typed. | All the options over the old words, and what was typed next went after them. | Its field is given nothing typed at each opening. |
| Space chose a setting's choice in a menu while the letters typed to reach it still added up. | Typed to a choice and pressed Space at once, it was chosen, where Radix takes the Space for another letter. | It is a letter there too, as on the menu's items. |

A third read, of Settings' code hosts, computers, account and dictation, and the shell's workspaces, runtime and WSL, found nothing more. What Windows and a Mac alone run there was read, not run.
## The board, a project, a task and what it made, beside Electron's

Their models, and the views where they ask or keep something, read handler by handler beside the renderer's on 25 December 2026 by a session that wrote none of it. Each mend has a test that failed before it, but where it says none.

| What was wrong | What the person met | Now |
| --- | --- | --- |
| Of several pull requests merged in turn, whether the first had landed couldn't be read, and it was never let go of. | Merging for ever, though nothing was. | The press is over, and why is said. |
| Bringing a branch's work in, or settling a conflict, was asked from the outputs of a lead that had gone, and started none. | The message waited in the queue for nobody. | The lead chosen is started with it, and one picked to take over waits no more. |
| Once a task was abandoned, its dialog offered every open pull request again; and it opened again where it had been closed meanwhile. | Those left open on purpose offered beside the one its host wouldn't close, and a dialog with nothing to do where only a branch was kept. | It offers those that wouldn't close, and ends where none is left. Which are left has a test; the dialog's use of it, and its staying closed, have none. |
| An issue's part in the task switched twice, the second answered first, showed the first again. | The switch back where they had moved it from. | The later stands. |
| Forgetting the conversation, pressed before a clear had answered, took the place of what the clear took. | What was cleared back in the thread meanwhile. | Both stay gone. |
| A merge its queue took out again kept Merge busy until the press answered. | Nothing to press, though the pull request was theirs to merge. | Merge can be pressed. |
| A comment waiting in the composer, on a file the change no longer has, opened that file. | A file that isn't there, in place of the one they were on. | It stays on a file the change has. |
| An earlier answer on a review's verdict or comments, or an earlier refusal of when a small change is reviewed, let go of whatever was chosen since. | The choice they had moved off, shown again. | Each lets go of its own. |
| An automation's page, asked for again by its address, as on the way back from a task or from its card, was opened anew; and the way back named the one last asked for, not the one open since. | What was half written on it gone, a new one's too, or another automation in its place. | The one open stays, and the way back names it. |
| A message sent from under the board that waited on its image brought the conversation in the board's place. | Taken from the board, with nothing said. | It comes once the message is taken. |
| A line's links, only some of which say where they start, were sorted by an order that doesn't hold. | Nobody was seen to meet it: over 20 of them at once can panic, as they do in a test. | Each that doesn't say goes after the one before it. |
| The form a review's draft is edited in knew each comment by its place, though the lead may draft it again under it. | Words written on one comment saved as another's, or not at all. | Each by its id: one that went goes, one that came starts from its words. |
| A drawing's address with a `%` before a letter of several bytes panicked the picture of a file. | Nobody: only the gallery draws it so. | It is a `%`. |
| A thought's first word was cut by the length of its small letters. | Nobody was seen to meet it: an OK written with the Kelvin sign left its comma before the rest. | It is cut by its own. |
| A row of the chats at the home's side stood in a box of its own in their list, so each was its only child to a selector. | Nobody: the gallery's story put its focus on the row above. | It is the list's own, as on the web. |

The one on a review's choices was Electron's too, and is mended in both; the rest are native's alone. Read after, whole: the project's conversation, home and its chats, automations and artifacts, their models and what their views ask or keep. Read in part: a task's rounds and standing, the board's cards, `kit-outputs`, `kit-board`, and `kit-thread`'s cards, searched for slices and for what is kept between frames. `kit-files`' notebook, media and bar were read whole. Not read: a task's graph.

## The states no story showed

The kit's classes native names that nothing had drawn (`conformance/ledger/unseen.ts`, `unshown`), each given a story on 26 December 2026 and drawn beside Electron's, in both themes. Each mend is held by its story, which differed before it.

| What was wrong | What the person met | Now |
| --- | --- | --- |
| A diagram opened bigger than its room was centred in it, its start pushed out of reach. | A tall diagram's top cut off, with no way to scroll to it. | It starts at its start, and is centred where it fits. |
| The field a sign-in's code is pasted in, on a worker, was as wide as the browser's plain one, not as its row. | A long code in a short field. | It fills its row. |
| A new repository's name its host refused had a red edge, which Electron's hasn't. | A field that looked otherwise. | Its edge is a field's; it is invalid to a screen reader, and why is under it. |
| A worker whose update failed said so in its button's name and in an alert inside it; the steps of an update were named Steps. | A screen reader said the failure twice, and not what the steps are of. | Once; and they are the update's, by its title. |
| The way to a canvas's room, among the boards' controls, had no description. | Nothing said on it past its name. | As Electron's. |
| Words in a terminal stood a pixel high on a screen of one pixel to a px. | Text a pixel off its cell. | They stand where xterm.js puts them. |
| The text beside an open Session options moved two pixels from where it stood closed. | A line that shifted as it was pressed. | It stays. |
| A notebook's words and its Markdown results were drawn as plain paragraphs, marks and all, and its pictures not at all. | Nobody: the app shows a notebook on its page for files, and only the gallery draws it so. | As the thread's markdown, with the drawings its cells hold. One held as a PNG is still an empty frame. |

Electron's own, found beside them and left as they are, for the owner to decide: its terminal draws the match chosen as a grey selection, not in the amber Althar asks for; switching how a find matches leaves the matches and their count as they were; and in the dark a white line stands at the matches' room beside the scrollbar. Native does what was asked in each.
