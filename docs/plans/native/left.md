# What the native app doesn't do yet

Found on 23 December by reading both apps whole, twice, side by side: each stand-in in the native crates, and each channel,
host member, kit prop and view model of Electron's. A line is one thing a person can meet, with who has it in brackets.
Whoever closes one takes its line out, with the comment in the code that said it. "To check" is one read in the code but
not yet seen to happen. Automations are left out, as they are being moved to main's newer ones.

## The conversation

- Back from a file opened inside a document beside the thread, the document's panel takes the focus; in Electron, the link
  that opened it, as the document stays under the file, hidden. [talk]
- What you said slides to where it goes only as a message comes or goes; in Electron, whenever anything of the thread does, as a
  task's card that folds to a line once it starts. `moving` (`shared/conversation/moving.rs`) could give the items' own `Rc` as
  `Options::revision`; to see first that a thread scrolled as its items change doesn't lag behind the wheel, and what it costs
  while an agent works ([motion.md](motion.md)). [talk]
- The conversation shown again from More: up to six messages in it rise into their places in Electron, and are there at once
  natively. [talk]

## Home, the board, the edge and the finder

- The words of the idea over Home's composer fade as they change; Electron's blur too, which GPUI has none of for a part. [window-home]

- The board shown from More: up to six cards on it rise into their places in Electron, where the page's one list holds the board's;
  natively the board's is its own, and is drawn afresh ([motion.md](motion.md)). [boards]
- The first project's tab grows into the strip as setting up ends; natively it is there with the strip. [shell]

## Settings and setting up


## What a browser gives by itself

- Ctrl+Backspace, Ctrl and an arrow and a double press take one character of Chinese or Japanese, where Chromium takes a word
  (だけ): ICU's list of them is 2 MB, 1.3 MB in the download. No line breaks by it. [the person's to decide]
- A word longer than its line may break a letter sooner or later than in Chromium, which measures the letter at the break by
  itself, and native with its kerning to the next. No other word is touched. [to do: shape the line's end again, in GPUI's
  wrapping and the kit's inline text]
- H.264 and AAC, so most .mp4 and .m4a files don't play ([shell.md](shell.md)): a licence. [the person's to decide]
- On Windows, words no font of the kit has are drawn in other faces than Electron's: Japanese and Thai narrower, Arabic among
  monospaced words wider, so a title may be cut or wrap elsewhere. DirectWrite is asked for them by the app's own list; Chromium
  has one by script. Emoji are flat there, without their newer font's gradients, a swatch alone (💱🏽) is another sign, and two
  accents on one letter (n̂̃) stand beside it. Read by its hard words on a Server 2025 runner; nothing of it looked for yet. [to do]
- On a Mac, a project's Arabic name in its tab is lighter and 12 px narrower than Electron's, though the same inside the window,
  and each emoji 1 to 1.5 px wider. [to do]
- On Linux, an Arabic title cut inside a word can run 3 px past its box, so its "…" shows two dots (`bun run windows --words right
  --screens 'project--board*'`, the first card). Not so with the fonts the kit's tests have. [to find]

## When something fails, or is unusual

Found on 24 December by reading Electron's main process, its preload and the runtime's parent against the shell.

- Dictation writes down what another app says through the speakers; Althar's own pages are silent meanwhile, where Electron's
  play on ([native.md](../native.md) has it measured). [the person's to decide]
- On Linux with no desktop portal there is no file picker, which is said with what to install, where Electron drew GTK's. Of
  the Debian computers that say what they have (popcon, December 2026), 92 have a portal for every 100 with an X server. GTK's
  would be a process of its own that loads GTK. [the person's to decide]
- A link with a name in it (`https://me@host`) isn't opened, on purpose; Electron opened it. [the person's to decide]

- A merge kept for later and put on hold doesn't hear that the person merged its pull request by hand: the task is Done, and the
  merging pill still says "#1 sent back. On hold. It goes back in when you say." In both apps, as it is the runtime's: the card's
  row is said from the held errand (`packages/runtime/src/coordinator/mergeLine.ts`, "On hold. It goes back in when you say."),
  and the errand stays `paused` with its step `waiting` (`connections/errands/errands.ts`). Until its step is done when its pull
  request merges, a notice's `errand` stays with the runtime too (`read/queries/items.ts`): passed on, the pill would say of the
  others merged by hand that they wait. `e2e/taskMerge.spec.ts` ends where it shows. [to do, after the switch]

## Once the branches rest

66 of the kit's classes are drawn in a state no story or spec shows: `conformance/ledger/unseen.ts`, under `unshown`. Each is
owed a story in `packages/ui`, compared as the others are; most seen first: finding in a terminal, a task's parts, saving an
artifact to a repository, a notebook's outputs. Thirteen written on 25 December found one difference, a name's space. [to do]

Files of over 2,000 lines, to split by what each part does, as the composer's, the tabs', what a project runs and the pages beside
were. Not while others work on them: every branch would merge each move.

- `kit`: `css/el.rs`, `text/inline.rs`, `css/value.rs`, `primitives/menu.rs`, `primitives/overlay.rs`
- `kit-outputs/src/change_view.rs`, `kit-board/src/next_line.rs`, `kit-thread/src/permission.rs`, `kit-thread/src/virtual_blocks.rs`,
  `kit-setup/src/agent_catalog.rs`, `kit-coordinator/src/task_launch.rs`
- `window`: `features/finder/finder.rs`, `views/window.rs`, `features/project/talk_view.rs`, `shared/thread/view.rs`,
  `features/board/view.rs`
- `shell/src/windows/chrome.rs`, `shell/src/windows/desktop.rs`, `app/src/hooks.rs`
