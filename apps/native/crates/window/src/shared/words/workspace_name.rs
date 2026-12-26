//! The workspace the window is on, as the window's words name it (`shared/words/workspaceName.ts`): another computer's by
//! its name (runner-1), this one's as this computer is named, in a sentence (`name`, this Mac) and at its start
//! (`title`, This Mac).

use althar_client::{HERE, Workspace};
use althar_words::words;

use super::device::device;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceName {
    pub remote: bool,
    pub name: String,
    pub title: String,
}

/// `useWorkspaceName`, from what it reads: whether the window's client is on a connection, and the name of the other
/// computer's workspace the host says is current (none where it says nothing, or where the current is this one's).
pub fn workspace_name(remote: bool, current: Option<&str>) -> WorkspaceName {
    if !remote {
        return WorkspaceName {
            remote,
            name: device().this.to_string(),
            title: device().This.to_string(),
        };
    }
    let text = words().app.shared.workspace_name;
    let name = current.unwrap_or(text.this_workspace).to_string();
    let title = if name == text.this_workspace {
        text.this_workspace_title.to_string()
    } else {
        name.clone()
    };
    WorkspaceName {
        remote,
        name,
        title,
    }
}

/// The workspace a screen is on, as the window calls it.
pub fn name_of(workspace: &Workspace) -> WorkspaceName {
    workspace_name(workspace.id != HERE, workspace.named().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_this_computer_a_remote_workspace_by_its_name_and_an_unnamed_one_as_this_workspace() {
        let here = workspace_name(false, None);
        assert_eq!(
            (here.name.as_str(), here.title.as_str()),
            (device().this, device().This)
        );
        let runner = workspace_name(true, Some("runner-1"));
        assert_eq!(
            (runner.name.as_str(), runner.title.as_str()),
            ("runner-1", "runner-1")
        );
        let unnamed = workspace_name(true, None);
        let text = words().app.shared.workspace_name;
        assert_eq!(unnamed.name, text.this_workspace);
        assert_eq!(unnamed.title, text.this_workspace_title);
    }
}
