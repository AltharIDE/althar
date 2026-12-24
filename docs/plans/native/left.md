# What the native app doesn't do yet

Found on 23 December by reading both apps whole, twice, side by side: each stand-in in the native crates, and each channel,
host member, kit prop and view model of Electron's. A line is one thing a person can meet, with who has it in brackets.
Whoever closes one takes its line out, with the comment in the code that said it. "To check" is one read in the code but
not yet seen to happen. Automations are left out, as they are being moved to main's newer ones.

## The conversation

- A panel the coordinator's conversation opens over the board is read, and reached by Tab, after the board it covers;
  in Electron, after the conversation. [talk]
- A table written as HTML, as a README's is, is read as its cells alone, without its rows. [talk]

## Home, the board, the edge and the finder

- The words of the idea over Home's composer fade as they change; Electron's blur too, which GPUI has none of for a part. [window-home]

## Settings and setting up


## What a browser gives by itself

- H.264 and AAC, so most .mp4 and .m4a files don't play ([shell.md](shell.md)): a licence. [the person's to decide]
- On Linux, an Arabic name set semibold is drawn in the system font's bold, where Electron's is lighter. [engine]

## When something fails, or is unusual

Found on 24 December by reading Electron's main process, its preload and the runtime's parent against the shell.

- Dictation writes down what another app says through the speakers; Althar's own pages are silent meanwhile, where Electron's
  play on ([native.md](../native.md) has it measured). [the person's to decide]
- On Linux with no desktop portal there is no file picker, which is said with what to install, where Electron drew GTK's. Of
  the Debian computers that say what they have (popcon, December 2026), 92 have a portal for every 100 with an X server. GTK's
  would be a process of its own that loads GTK. [the person's to decide]
- A choice pressed in a select opened after typing gives focus back to its field with no ring, where Chromium's shows it: focus moved by a script shows as what had it did. [engine]
- On a Mac, an account that isn't an administrator's gets no updates, where Electron's asked for a password. [platforms]
- On a Mac, Edit has no Speech or Substitutions. [platforms]
- A public page beside a conversation that reads from this computer is refused without a word (to check in both). [platforms]
- A link with a name in it (`https://me@host`) isn't opened, on purpose; Electron opened it. [the person's to decide]

## The web's own, the same in both

Faults native has because it does what the web does, left so in both until the web's is mended.

- In a narrow conversation (a window 880 px wide, the board beside it), a new project's card for a code host and a tracker is
  wider than its room, and its Connect buttons are cut: `FirstConnections.module.css`'s `.card` is a grid with no
  `minmax(0, 1fr)`. Electron's thread scrolls sideways to them; native's doesn't.
- Under a step whose agent stopped twice, a task says "Thinking" above "Stuck". Seen in `waiting--failed-step` of the whole
  windows (`bun run windows --screens 'waiting--failed-step'`).
- In the welcome's picture of a task's graph, "You asked" is cut to "You as…": `StepGraph.tsx` measures its markers by
  `getBoundingClientRect` while the picture is drawn smaller. Seen in `screens-welcome--makers`.
