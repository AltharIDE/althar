# What the native app doesn't do yet

Found on 23 December by reading both apps whole, twice, side by side: each stand-in in the native crates, and each channel,
host member, kit prop and view model of Electron's. A line is one thing a person can meet, with who has it in brackets.
Whoever closes one takes its line out, with the comment in the code that said it. "To check" is one read in the code but
not yet seen to happen. Automations are left out, as they are being moved to main's newer ones.

## The conversation

- Shift with a click extends nothing after a plain click, nor do the arrows with Shift. [talk]
- Copying a selection made across messages never drawn leaves those out (to check). [talk]
- A panel the coordinator's conversation opens over the board is read, and reached by Tab, after the board it covers;
  in Electron, after the conversation. [talk]
- A table written as HTML, as a README's is, is read as its cells alone, without its rows. [talk]

## The composer

- A chat on no project offers commands that need a board: Scratch, Board, Make it a change, Run (to check). [talk]

## Home, the board, the edge and the finder

- The words of the idea over Home's composer fade as they change; Electron's blur too, which GPUI has none of for a part. [window-home]

## Settings and setting up


## What a browser gives by itself

- H.264 and AAC, so most .mp4 and .m4a files don't play ([shell.md](shell.md)): a licence. [the person's to decide]
- Spelling, underlined and corrected. [engine]
- On Linux, an Arabic name set semibold is drawn in the system font's bold, where Electron's is lighter. [engine]

## When something fails, or is unusual

Found on 24 December by reading Electron's main process, its preload and the runtime's parent against the shell.

- A failure in the app's own code on the window's thread closes Althar without a word, and its crash report rarely gets out first. [shell]
- "Clear cookies and storage" leaves what a frame from another site stored, and what any did where the list of sites couldn't be written. [window-computers]
- With the network gone in the middle of a large send to a paired workspace, the window says it is connected for minutes. [window-computers]
- About's Show says nothing where the system couldn't open the folder. [window-computers]
- Dictation hears the microphone as it is: no noise suppression, echo cancellation or levelling. [talk]
- On Linux without PulseAudio's or PipeWire's library, dictation can't record, where Chromium went on to ALSA. [platforms]
- On Linux with no desktop portal there is no file picker, which is said, where Electron drew its own. [platforms]
- On Linux, sign-ins kept by an Althar started with `--password-store=kwallet` aren't found. [platforms]
- On a Mac, an account that isn't an administrator's gets no updates, where Electron's asked for a password. [platforms]
- On a Mac, Edit has no Speech or Substitutions. [platforms]
- A picture over 64 MB doesn't open in the viewer (to check). [window-task]
- A public page beside a conversation that reads from this computer is refused without a word (to check in both). [platforms]
- A link with a name in it (`https://me@host`) isn't opened, on purpose; Electron opened it. [the person's to decide]
