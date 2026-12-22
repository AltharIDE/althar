//! The settings' sections, by what each is about, as the Settings tab lists them down its side and its address names them
//! (`features/settings/setting/sections.ts`): the agents and the code hosts Althar works with, and what the agents are
//! given; how its work goes, where it runs and its own ways; then which Althar this is.

use althar_words::words;

use crate::shared::words::device;

/// The sections in their groups, a little apart down the side.
pub const GROUPS: [&[&str]; 3] = [
    &[
        "agents",
        "mcp-servers",
        "skills",
        "instructions",
        "code-hosts",
    ],
    &[
        "tasks",
        "pull-requests",
        "computers",
        "this-mac",
        "notifications",
        "appearance",
        "editor-and-browser",
    ],
    &["about"],
];

/// What a workspace keeps, in a window on it: its agents and what they're given, how its tasks go, where they run.
pub const HOME_SECTIONS: [&str; 8] = [
    "agents",
    "mcp-servers",
    "skills",
    "instructions",
    "code-hosts",
    "tasks",
    "pull-requests",
    "computers",
];

/// What this computer keeps, whichever workspace its window is on, with which Althar this is.
pub const CLIENT_SECTIONS: [&str; 5] = [
    "this-mac",
    "notifications",
    "appearance",
    "editor-and-browser",
    "about",
];

/// A group down the side: under a heading, in a window on another computer's workspace; else as [`GROUPS`] has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionGroup {
    pub title: Option<String>,
    pub sections: Vec<&'static str>,
}

/// The groups down the side: in a window on another computer's workspace, that workspace's sections under its name, then
/// this computer's; in this computer's own window, as [`GROUPS`] has them.
pub fn groups_for(remote: bool, workspace: &str) -> Vec<SectionGroup> {
    if remote {
        return vec![
            SectionGroup {
                title: Some(workspace.to_owned()),
                sections: HOME_SECTIONS.to_vec(),
            },
            SectionGroup {
                title: Some(device().This.to_owned()),
                sections: CLIENT_SECTIONS.to_vec(),
            },
        ];
    }
    GROUPS
        .iter()
        .map(|group| SectionGroup {
            title: None,
            sections: group.to_vec(),
        })
        .collect()
}

/// A section's title, by its id.
pub fn section_title(section: &str) -> String {
    let sections = &words().app.settings.sections;
    match section {
        "account" => sections.account,
        "agents" => sections.agents,
        "mcp-servers" => sections.mcp_servers,
        "skills" => sections.skills,
        "instructions" => sections.instructions,
        "code-hosts" => sections.code_hosts,
        "tasks" => sections.tasks,
        "pull-requests" => sections.pull_requests,
        "computers" => sections.computers,
        "this-mac" => return sections.this_mac(device().this),
        "notifications" => sections.notifications,
        "appearance" => sections.appearance,
        "editor-and-browser" => sections.editor_and_browser,
        _ => sections.about,
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::tabs::SETTINGS_SECTIONS;

    /// Every section but the account's, which is the card on top of the side, is down the side once, whichever the window.
    #[test]
    fn lists_every_section_once_wherever_the_window_is() {
        for groups in [groups_for(false, ""), groups_for(true, "runner-1")] {
            let mut listed: Vec<&str> = groups
                .iter()
                .flat_map(|group| group.sections.clone())
                .collect();
            listed.sort_unstable();
            let mut all: Vec<&str> = SETTINGS_SECTIONS
                .into_iter()
                .filter(|one| *one != "account")
                .collect();
            all.sort_unstable();
            assert_eq!(listed, all);
        }
        let elsewhere = groups_for(true, "runner-1");
        assert_eq!(elsewhere[0].title.as_deref(), Some("runner-1"));
    }
}
