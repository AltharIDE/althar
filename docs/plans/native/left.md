# What the native app doesn't do yet

Found on 23 December by reading both apps whole, side by side: each stand-in in the native crates, and each channel, host
member, kit prop and view model of Electron's. Each line is something a person can meet. Whoever closes one takes its line
out, with the comment in the code that said it. "To check" is one read in the code but not yet seen to happen.
Automations are left out, as they are being moved to main's newer ones.

## The conversation

- A task a lead started is a plain line where it was, not a chip that says how the task stands.
- A link pasted to an issue or a pull request stays an address in the person's words, not its key.
- A document open beside the thread draws no pictures it names, has no Changes where the task changed it, isn't read again as
  it opens again (to check), nor as the lead edits it while settling a review.
- The latest handoff shows its own pictures, not the task's whole gallery as it stands.
- Trust, under a review bot's comment, says nothing there of what became of it.
- Signing in is offered for an agent the person turned off, under a call to a server, a turn that failed and a stuck step.
- Shift with a click extends nothing after a plain click, nor do the arrows with Shift; and copying a selection made across
  messages never drawn leaves those out (to check).
- What a preset offers to keep of a plan's parts never shows; the kit's `PresetOffer` is there, unused.
- What didn't come in from the person's other tools is one line: no list of what and why, and no Try again.
- An artifact in the thread that started it has an empty well where its picture goes (`artifact_picture.rs`).
- The servers other tasks left running that hold a place, under the newest waiting task's card.
- Code named in a message opens as it is now even where its lines were rewritten since: the contract's type reads the wire's
  `null` as nothing said (`CodeFileSince.now`).
- Code opened from a document beside the thread has no Back, and closing it leaves the document; opened from a canvas, it
  closes the canvas.
- Show earlier, after clearing the chat, doesn't bring the line where the cleared part starts to the top.
- After Undo from here, or clearing the chat, the composer may not get the keys (to check).
- A trackpad's pinch on the step graph, and the arrow keys among sub-agents' rows.

## The composer

- It can be typed in while dictating.
- The arrows take the lit row of the model browser out of sight.
- Send now and Queue don't say what each means as the pointer rests on them.
- Pasting or cutting within a second of typing is one Undo with it.
- A comment taken off doesn't fade, and ⌘Z may not bring it back (to check).
- Move task to…, and an artifact's first words, pick a model without All models or Make default.
- A chat on no project offers commands that need a board: Scratch, Board, and Make it a change or Run (to check).
- A file added in a window on another computer's workspace says it couldn't be read, not that files don't go there yet.

## Changes, code and tables

- A change that can't be read says it is being read for ever, in the code panel.
- A task's header says "this Mac" of another computer, as a stuck step's card does, and in small letters where it starts.
- On the graph, a review's popover leaves out its verdict's words, and a permission's doesn't take the keys (to check).
- Open on a run in the header's parts goes by where links open, not beside the conversation always; and a started task's
  countdown there moves once a minute.
- In a diff, the arrows don't go from line number to line number, nor Shift with them pick several, so the keys can't
  comment on any line but the first.
- Nothing sticks (`position: sticky` is read as `relative`): line numbers slide away as code scrolls sideways, and the head
  of a table in its panel, the model browser's headings, the notes under a wide diff's lines, and what a task changed beside
  its outputs scroll out of sight.

## Pages, canvases and files

- A page's comment opened from its chip does nothing where what it is on is gone from the page.
- A canvas's comment is never marked as on an earlier version.
- The pin of a canvas's comment already sent does nothing.
- A canvas of boards forgets how it was shown as it closes, or as its version changes.
- Its keys (V, H, U, !, ), +, −) work only with the focus in the boards.
- A file that can't be shown offers only Try again, even one too large, never its own app.
- ⌘F with the focus beside a document's page, not in it (to check).
- Saving and downloading a whole version of an artifact, and a comment on part of a canvas's document.

## Home, the board, the edge and the finder

- The idea over Home's composer turns while the person is in it, and changes at once where Electron's glides.
- A chat opened again doesn't take the keys (to check).
- A project tab's dot and Home's count stay lit after Merge until the runtime answers (to check).
- The finder ranks on the window's own thread, so a large catalog may hold up what is typed (to check).

## Settings and setting up

- New project can be changed while it is being made; and after Add on a repository found here, the keys go nowhere.
- Manage workspaces: Escape on a connection being edited closes the whole dialog; Undo stays after it can't; typing while a
  host is checked doesn't call the check off.
- Connect a workspace: one page takes another's place at once, where Electron's morphs.
- In a window on another computer's workspace, a project's repositories say "this Mac".
- Push to… is offered where an older workspace can't publish.
- Behind the accounts flag: Pair a phone never says it reaches from anywhere, Connect a workspace says it does with accounts
  off, and a picture that can't be read says nothing.
- Whether a call may be made here is asked only of the workspace's version (`Calls::can_call`), not of what it says this
  connection may call; the finder never offers Allow on a workspace paired over HTTPS.
- An other tool's panel opened at the foot of New project isn't brought into view.
- The welcome's scenes are there at once, not drawn.

## Names cut short

The kit shows an element's `title`, but these were ported before it did, and say nothing as the pointer rests on them: the
run or terminal in the foot's head; a model's short name; a picture's caption, opened; the branch a peek at code names; a
server's or skill's tile; the names in Setting up a project, on its board and in the workspace's welcome; a workspace, its host and its
projects in Manage workspaces; and the workspace leading the bar.

## What a browser gives by itself

- Menus and selects stay open as another app comes to the front.
- Dragging a picture, a link or words out of a page into another app.
- H.264 and AAC, so most .mp4 and .m4a files ([shell.md](shell.md)).
- A proxy that signs in with the system's account, for reports and updates (to check).
- On a Mac, a folder's picker is a window of its own, not a sheet, and doesn't follow an alias.
- Spelling, underlined and corrected.
- Rich text on the clipboard: copied words lose their bold, links, lists and tables where they are pasted.
- Text or a link dragged in from another app.
- On Linux, words selected are not the primary selection, and the middle button doesn't paste it.
- The caret blinks at 500 ms whatever the system says; on Windows the middle button doesn't scroll (both to check).
- Windows' contrast themes ([native.md](../native.md)).
