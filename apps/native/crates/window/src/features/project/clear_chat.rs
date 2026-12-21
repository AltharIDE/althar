//! Clearing the coordinator's chat from the project's conversation (the renderer's `features/project/clearChat.tsx`). One
//! question, asked from two places: /clear in the composer, which opens it on clearing the view; and the context ring's
//! foot, which opens it on forgetting the conversation, so it reads as the warning it is. Nothing is forgotten until the
//! question's own button is pressed: there is no shortcut to it.
//!
//! The rules of `useClearChat` are here; the hook itself is the view model's. It keeps `asking` (the [`ClearKind`] the
//! dialog is open on, or none) and a ref to the ring's foot button, to return focus to. It makes `line` (the cleared line,
//! where [`cleared_line_shown`]; its Show earlier and Back to now call `showEarlier(true/false)` and its Undo
//! `undoClearView`), `dialog` (open on `asking` while the coordinator's view is read; its clear calls `clearView` for the
//! view and `forgetConversation` for the conversation, its close sets `asking` to none), `ring` (`onClear` asks to forget),
//! `ask` (asks to clear the view where the conversation is forgettable) and `command`.

/// What typed in the composer asks the same.
pub const CLEAR_COMMAND: &str = "/clear";

/// What the dialog is opened on.
// kit: thread/ClearKind once the kit is the model's to name
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearKind {
    /// Only the view.
    View,
    /// The conversation too.
    Forget,
}

/// What the composer's text came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Not the command: sent as words.
    Not,
    /// The command: it is not sent, and the question opens on this where there is a conversation to clear.
    Asks(Option<ClearKind>),
}

impl Command {
    /// Whether the composer's text was the command: asked then, and it is not sent.
    pub fn is_command(self) -> bool {
        self != Command::Not
    }
}

/// The composer's text, if it asks to clear. With no conversation there is nothing to clear: the words are not sent to
/// the coordinator either.
pub fn command(body: &str, forgettable: bool) -> Command {
    if body.trim() != CLEAR_COMMAND {
        return Command::Not;
    }
    Command::Asks(forgettable.then_some(ClearKind::View))
}

/// Where the cleared view begins, at the top of the thread: none while the view is whole, or has more before it to read.
/// With the earlier conversation open it stays, its way back with it, whatever more of that conversation there is to read.
pub fn cleared_line_shown(cleared: bool, earlier: bool, earlier_open: bool) -> bool {
    cleared && !(earlier && !earlier_open)
}
