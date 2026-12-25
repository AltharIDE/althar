# A review of the native half

The crates only the native app has (`app`, `shell`, `client`, `store`, `contract`, `web`, `web-helper`, `web-view`, `terminal`), read whole on 24 December 2026 for faults and not for style, by a session that wrote none of them: what is lost as Althar is killed at each step that writes, two of the same thing at once, an answer that comes too late, what others send taken on trust, locks held over waits, queues with no end, `unsafe`, and errors nobody hears of. The shared half is reviewed apart.

Most were found by reading. The run's secret given to a page was also seen on the engine: the live test failed before the mend. Each mend has a test, but where it says none.

## Lost, or let out

| What was wrong | What the person met | Now |
| --- | --- | --- |
| The window's state (`window-state.json`: drafts, tabs, lanes) that couldn't be read for a moment was taken for a first launch: Electron's copy, as old as the move, was read again and written over it. One that was damaged was written over with nothing. | Every draft and tab since the move gone, without a word. | Tried again, then put beside as `….damaged-<when>`, said in main.log, and never taken for a first launch (`window/src/state/disk.rs`). |
| Electron's storage that couldn't be read at the first launch was never read again. | Drafts and tabs not moved, for good. | Tried at each launch until it is read, what was written here since kept over it. |
| A write of the state that failed (a full disk, a file another program holds) was dropped. | The last words typed gone at the next launch. | Kept, tried again, and said once in the log. Writes rest half a second between them, which is the most a crash loses. |
| `desktop.json` that couldn't be read was written anew with the one key changed. | Every other preference gone. | Left alone where it can't be read; put beside where it is damaged. Electron's main still writes over it: not changed. |
| Small files took their name before their bytes were on the disk: the state, `desktop.json`, and on Windows the key that opens every secret. | After a power cut, an empty file. | One way to write them, `althar_client::kept`. |
| A page beside a conversation could give its own navigation a run's secret, by `window.open` or `history.back()` to an address the person had typed. | A site they went on to could send the run on their worker a request, though not read its answer. | Only what Althar itself asked for carries it (`web-helper/src/schemes.rs`). |
| Trusting a worker's host key read `known_hosts` and wrote it anew. One that couldn't be read was replaced by one line. | Every host trusted before unknown again; with no `~/.ssh`, "Running" for ever. | Added to its end, and said where it can't be. |

## Stops, or never starts

| What was wrong | What the person met | Now |
| --- | --- | --- |
| A server or proxy answering a code host's call with a status outside 200–599 threw in the runtime, which took it for the app gone. | Every agent stopped; Althar quit after four in a minute. | That call fails alone, at both ends of the pipe. |
| After Althar was killed, the next one found the profile held by the runtime still stopping, and said another Althar had it open. A runtime that hung as it stopped held it until ended by hand. | Nothing to close, and nothing to do. | It waits out the runtime an earlier Althar left (`runtime.pid` in the profile), and a runtime whose app has gone ends within 20 seconds. |
| Opening Althar while it quit was heard by the one quitting, and opened nothing; after five seconds of it, a second Althar opened with no lock on the profile. | Althar closed and didn't come back, or two wrote over each other. | The launch waits for the first to go, and takes its place. |
| A restart into an update that couldn't go in quit, and opened nothing. | Althar gone. | The version there is opens again. |
| One environment variable or argument that isn't Unicode ended Althar as it started. | No window, at each launch. | Left out, or read without that letter. |
| Trying again on a profile in use, once the runtime that said so had gone, started nothing. | The opening screen for ever. | A runtime starts. |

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

## Left

- **A worker's preview whose page crashes** keeps its last frame, with no word and no way to load it again. It needs words and a look.
- **A terminal's repeat escape** (`CSI n b`) turns eight bytes into 65,535 letters on the window's thread. Not measured.
- **A call called off after its connection is made** may still be sent, so a comment said to have failed can arrive.
- **Two profiles share the updater's folder**: one's download can take away the other's. Electron does the same.
- **An AppImage's install as Althar quits** is waited for with no limit.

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

All but the last two were Electron's too, and are mended in both, but for the first, which was only native.

Read since, for the same faults: the kit's composer, outputs, chrome and screens, whole where they keep something between frames. A press is never made twice by two presses before a frame: the vendored GPUI draws a window that has changed before it hears the next.

Left, the same in Electron:

- **A name refused** (a task's, a project's, an account's, an automation's) goes back as it was, with why, and without what was typed: one line.
- **A stack of permissions** starts afresh where one answer didn't go through, on the first that waits: a note being written on another by then is gone.
- **A comment half written on one file's lines** goes as another file is opened.

Not read closely: the window's own views past what they send and what they index; of those, the task's, the project's conversation's, the board's and the home's are the longest.

## The changes, the board, home and a project

`kit-outputs`, `kit-board` and the window's board, home and project views, read on 25 December 2026 by the session that wrote much of them: by kind of fault, not whole. A comment being written on a line, which it found too, is in the table above. Each mend has a test, but where it says none.

| What was wrong | What the person met | Now |
| --- | --- | --- |
| What was written in a new chat while it started went with it, where it didn't start. | Those words gone. Electron does the same: not changed. | They are in Home's composer, after the words it began with. |
| An aside that left Scratch by itself while the board was put away flew to a card nobody drew. | The conversation drawn every frame, for good. | It is over after 30 frames. |
| A thread knew whether its items were the same by their address, which another list can be made at once the first is gone. | Nobody was seen to meet it: a message taken back, or a view cleared, made a list for each draw, so what came next could have stayed undrawn. | It holds the address, and those lists are the same while they say the same. |
| A new aside that couldn't start, started again with its words, opened over whatever the person had gone to. | Taken from what they read. Electron does the same: not changed. | It opens only where they still wait on it. |
| Two settled tasks' pull requests closed at once shared one mark. | The first's row free to press again, and only the last's failure said. Electron does the same: not changed. | Each row has its own. |
| Abandon, asked of a plan that hadn't begun, stayed open as it began. | Work abandoned by a question that doesn't say there is any. Electron does the same: not changed. | The question goes. Its rule has a test, the screen's use of it none. |
| A row of Up next that left with its menu open or the pointer on it kept both. | Back in the line, its menu opened by itself. | It is a row like any other. |
| An error dismissed over a project stayed so after it was mended. | The same failure later not said. | It is said again. |

Left, the same in Electron: closing the changes while a comment is being written, by its close or a press outside, loses the words.
