//! A permission's command on the board, the home and the glance (`shared/calls/callCommand.ts`): said once, short. What
//! the agent asked is often the command itself, so the title keeps to its first line, and the command is left out where
//! the title is it. The whole of it is in the task, where the permission's card shows every line.

use althar_words::words;

/// What the kit's `commandGlance` makes of a command: how many lines it shows, and whether it says what it leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glance {
    pub lines: usize,
    pub has_summary: bool,
}

/// `/\n|^.{121,}/s`: a newline anywhere, or more than 120 characters.
fn is_long(text: &str) -> bool {
    text.contains('\n') || text.encode_utf16().count() > 120
}

/// Whether the title is the command itself, and says more than one short command.
fn is_script(title: &str, command: Option<&str>, glance: &dyn Fn(&str) -> Glance) -> bool {
    let said = command.unwrap_or(title);
    if command.is_some_and(|command| command != title) && !is_long(title) {
        return false;
    }
    if is_long(said) {
        return true;
    }
    let glanced = glance(said);
    glanced.lines > 1 || glanced.has_summary
}

/// What the agent asked, on one line: its title, or where that is the command, a plain heading above the command.
pub fn title_of<'a>(
    title: &'a str,
    command: Option<&str>,
    glance: &dyn Fn(&str) -> Glance,
) -> &'a str {
    if !is_script(title, command, glance) {
        return title;
    }
    let said = words().app.conversation.call_command;
    if is_long(command.unwrap_or(title)) {
        said.script
    } else {
        said.commands
    }
}

/// The command to show under the title, as it reads at a glance; none where the title is the command and is one short
/// command.
pub fn command_of(
    title: &str,
    command: Option<&str>,
    label: Option<&str>,
    glance: &dyn Fn(&str) -> Glance,
) -> Option<String> {
    let said = command.unwrap_or(title);
    if command == Some(title) && !is_script(title, command, glance) {
        None
    } else {
        Some(label.unwrap_or(said).to_string())
    }
}
