//! What a project opens on, when something asks: a view, of its settings a section, and of its automations the one open, or
//! `new`.

use serde_json::{Map, Value};

use super::rooms::Room;

/// A section of a project's settings, as the contract lists them (`PROJECT_SETTINGS_SECTIONS`).
// project_settings: sections::ProjectSection once ported
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectSection {
    General,
    Code,
    Tasks,
    Rules,
    Running,
    Instructions,
    Notes,
}

impl ProjectSection {
    pub const ALL: [ProjectSection; 7] = [
        ProjectSection::General,
        ProjectSection::Code,
        ProjectSection::Tasks,
        ProjectSection::Rules,
        ProjectSection::Running,
        ProjectSection::Instructions,
        ProjectSection::Notes,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ProjectSection::General => "general",
            ProjectSection::Code => "code",
            ProjectSection::Tasks => "tasks",
            ProjectSection::Rules => "rules",
            ProjectSection::Running => "running",
            ProjectSection::Instructions => "instructions",
            ProjectSection::Notes => "notes",
        }
    }
}

/// The section a value names, if it names one.
pub fn project_section_of(value: Option<&Value>) -> Option<ProjectSection> {
    let text = value?.as_str()?;
    ProjectSection::ALL
        .into_iter()
        .find(|section| section.as_str() == text)
}

/// What a project opens on, when something asks: a view, of its settings a section, and of its automations the one open, or
/// `new`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectSearch {
    pub room: Option<Room>,
    pub section: Option<ProjectSection>,
    pub automation: Option<String>,
}

/// The view an address names, if it names one.
fn room_of(value: Option<&Value>) -> Option<Room> {
    let text = value?.as_str()?;
    Room::ALL.into_iter().find(|room| room.as_str() == text)
}

/// What an address asks a project to open on, of what it says.
pub fn project_search_of(search: &Map<String, Value>) -> ProjectSearch {
    ProjectSearch {
        room: room_of(search.get("room")),
        section: project_section_of(search.get("section")),
        automation: search
            .get("automation")
            .and_then(Value::as_str)
            .filter(|automation| !automation.is_empty())
            .map(str::to_owned),
    }
}

/// Where one of a project's settings is: its Settings view, at a section.
pub fn settings_search(section: ProjectSection) -> ProjectSearch {
    ProjectSearch {
        room: Some(Room::Settings),
        section: Some(section),
        automation: None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn search_of(value: Value) -> ProjectSearch {
        project_search_of(value.as_object().unwrap_or(&Map::new()))
    }

    #[test]
    fn reads_what_an_address_asks_a_project_to_open_on_and_leaves_out_what_isnt_one() {
        assert_eq!(
            search_of(json!({ "room": "settings", "section": "rules", "automation": "new" })),
            ProjectSearch {
                room: Some(Room::Settings),
                section: Some(ProjectSection::Rules),
                automation: Some("new".to_owned()),
            }
        );
        assert_eq!(
            search_of(json!({ "room": "kitchen", "section": 3, "automation": "" })),
            ProjectSearch::default()
        );
    }

    #[test]
    fn says_where_one_of_a_projects_settings_is() {
        assert_eq!(
            settings_search(ProjectSection::Notes),
            ProjectSearch {
                room: Some(Room::Settings),
                section: Some(ProjectSection::Notes),
                automation: None,
            }
        );
    }
}
