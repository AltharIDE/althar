//! What a lead could see of the person's skills, as lines of its thread, and which of them a call read.

use std::path::Path;

use althar_agents::paths::real;
use althar_agents::servers::SeenSkill;
use althar_kit::js::{self, patterns};
use althar_record::json::Json;
use althar_record::{Writing, fields};

use super::Inner;
use crate::acts::ActError;
use crate::content;
use crate::items::{Content, add_item, update_item};
use crate::reads::rows;
use crate::system::paths;
use crate::tools::calls::command_in;

/// The folders an agent works in, each also as its real path, which is how an agent may say one under it (`/home` a link to
/// `/var/home`).
async fn spelled_both(folders: &[String]) -> Vec<String> {
    let folders = folders.to_vec();
    let both = tokio::task::spawn_blocking(move || {
        let real = |folder: &str| Some(real(Path::new(folder))?.to_str()?.to_owned());
        let both = |folder: String| [Some(folder.clone()), real(&folder)];
        folders.into_iter().flat_map(both).flatten().collect()
    });
    both.await.unwrap_or_default()
}

/// Whether a path is inside a folder: the folder itself isn't.
fn inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with(['/', '\\']))
}

/// A line of the thread saying what a lead could see: the whole list as it stands, and what it changed from the line
/// before.
struct Line {
    id: String,
    session_id: Option<String>,
    content: Content,
}

impl Line {
    fn hidden(&self) -> bool {
        self.content.is("hidden")
    }

    /// Whose line it is: the agent it names, which lines from before it said so have in their title.
    fn lead(&self) -> &str {
        self.content.text_of("lead").unwrap_or_else(|| {
            let title = self.content.text_of("title").unwrap_or_default();
            title.split(" could see ").next().unwrap_or_default()
        })
    }

    /// The names of the skills it lists; none where it keeps no list.
    fn names(&self) -> Option<Vec<String>> {
        match self.content.get("skills") {
            Some(Json::List(skills)) => Some(names_in(skills)),
            _ => None,
        }
    }
}

fn names_in(skills: &[Json]) -> Vec<String> {
    let names = skills.iter().filter_map(|skill| skill.text_of("name"));
    names.map(str::to_owned).collect()
}

/// The thread's lines of what its lead could see, newest first. Each carries its whole list.
fn lines(writing: &Writing<'_>, thread_id: &str) -> Result<Vec<Line>, ActError> {
    writing.read(|connection| {
        rows(
            connection,
            "SELECT id, content, provider_session_id FROM thread_items
      WHERE thread_id = ?1 AND kind = 'notice' AND json_extract(content, '$.role') = 'skills'
      ORDER BY sequence DESC",
            [thread_id],
            |row| {
                let json: String = row.get(1)?;
                Ok(Line {
                    id: row.get(0)?,
                    session_id: row.get(2)?,
                    content: Content::read(althar_domain::ThreadItemKind::Notice, &json)
                        .unwrap_or_else(|| content!(Notice;)),
                })
            },
        )
        .map_err(ActError::from)
    })
}

const NAMES_SHOWN: usize = 3;

fn names_of(names: &[String]) -> String {
    match names.get(..NAMES_SHOWN) {
        Some(first) if names.len() > NAMES_SHOWN => {
            let more = names.len() - NAMES_SHOWN;
            format!("{} and {more} more", first.join(", "))
        }
        _ => names.join(", "),
    }
}

patterns! {
    // Commands that print a file, for a shell command that reads a skill's `SKILL.md`.
    PRINTS = new(r"\b(cat|sed|head|tail|less|more|bat|nl|awk)\b");
}

/// The paths a call says it touches.
fn located(content: &Content) -> Vec<&str> {
    match content.get("locations") {
        Some(Json::List(locations)) => locations
            .iter()
            .filter_map(|at| at.text_of("path"))
            .collect(),
        _ => Vec::new(),
    }
}

impl Inner {
    /// Keeps on the session what its agent could see, as lines of the thread. The first says what its lead could see, once;
    /// a later session adds a line only where the names changed, and says which. A session that hears more updates its own
    /// line, and one that ends up where the last left it hides it again. Another lead says it afresh, as it is another
    /// agent's.
    pub(super) async fn saw_skills(
        &self,
        lead: &str,
        skills: &[SeenSkill],
    ) -> Result<(), ActError> {
        let works_in = spelled_both(&self.place.folders).await;
        let mut skills = skills.to_vec();
        skills.sort_by(|a, b| js::by_language(&a.name, &b.name));
        let shown: Vec<Json> = skills
            .iter()
            .map(|skill| {
                let own = works_in.iter().any(|folder| inside(&skill.path, folder));
                fields! {
                    "name" => &skill.name,
                    "path" => &skill.path,
                    "from" => if own { "repository" } else { "person" },
                }
            })
            .collect();
        let (at, lead) = (self.place.at.clone(), lead.to_owned());
        let ledger = &self.writes.ledger;
        ledger
            .write(None, move |writing| saw(writing, &at, &lead, shown))
            .await
    }

    /// The skills a finished call read the `SKILL.md` of, of those the thread says its agent could see: all Codex shows of
    /// using one. A file read, or a shell command that prints it: never one that only names it. An agent that says what it
    /// loads has said so.
    pub(super) async fn read_skills(&self, content: &Content) -> Result<Json, ActError> {
        let nothing = Json::Fields(Vec::new());
        let kind = content.text_of("kind");
        if content.get("skill").is_some()
            || content.text_of("status") != Some("completed")
            || !matches!(kind, Some("read" | "execute"))
        {
            return Ok(nothing);
        }
        let paths_read = located(content);
        let command = match content.get("rawInput") {
            Some(input) if kind == Some("execute") => command_in(input).unwrap_or_default(),
            _ => String::new(),
        };
        if !command.contains("SKILL.md")
            && !paths_read.iter().any(|path| path.ends_with("SKILL.md"))
        {
            return Ok(nothing);
        }
        let printing: Vec<&str> = command
            .split("&&")
            .flat_map(|part| part.split(['|', ';']))
            .filter(|part| PRINTS.test(part))
            .collect();
        let thread_id = self.place.at.thread_id.clone();
        let ledger = &self.writes.ledger;
        let lines = ledger
            .write(None, move |writing| lines(writing, &thread_id))
            .await?;
        // The line the marks read: the newest one the thread shows, which each session's report keeps current, not a hidden
        // one it left behind.
        let line = lines.iter().find(|line| !line.hidden());
        let Some(Json::List(skills)) = line.and_then(|line| line.content.get("skills")) else {
            return Ok(nothing);
        };
        let works_in = spelled_both(&self.place.folders).await;
        let paths = paths();
        let is_read = |path: &str| {
            // From the repository too, as Windows spells it and with forward slashes, which agents' shells take there as
            // well.
            let mut spellings = vec![path.to_owned()];
            for folder in works_in.iter().filter(|folder| inside(path, folder)) {
                let from = paths.relative(folder, path);
                spellings.push(from.replace('\\', "/"));
                spellings.push(from);
            }
            let named = |one: &String| {
                paths_read.contains(&one.as_str())
                    || printing.iter().any(|part| part.contains(one.as_str()))
            };
            spellings.iter().any(named)
        };
        let read = skills
            .iter()
            .filter(|skill| is_read(skill.text_of("path").unwrap_or_default()));
        let names: Vec<&str> = read.filter_map(|skill| skill.text_of("name")).collect();
        if names.is_empty() {
            return Ok(nothing);
        }
        Ok(fields! { "skill" => fields! { "names" => names, "reported" => false } })
    }
}

fn saw(
    writing: &Writing<'_>,
    at: &crate::items::At,
    lead: &str,
    shown: Vec<Json>,
) -> Result<(), ActError> {
    let all = lines(writing, &at.thread_id)?;
    if all.is_empty() && shown.is_empty() {
        return Ok(());
    }
    // This session's own line, if its last is: what it changed is from the line before.
    let own = all
        .first()
        .filter(|last| last.session_id == at.session_id && last.lead() == lead);
    // What the thread last said of this lead: a line it hid says nothing.
    let before = all.iter().find(|line| {
        own.is_none_or(|own| own.id != line.id) && !line.hidden() && line.lead() == lead
    });
    let base = || {
        content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "role" => "skills",
            "lead" => lead,
            "skills" => shown.clone(),
        )
    };
    // Its own line as it says now, or a line where it has none.
    let say = |title: String| -> Result<(), ActError> {
        let mut content = base();
        content.set("title", title);
        match own {
            Some(own) if own.content.says_the_same(&content) => {}
            Some(own) => drop(update_item(writing, &at.project_id, &own.id, &content)?),
            None => drop(add_item(writing, at, &content)?),
        }
        Ok(())
    };
    let names = names_in(&shown);
    let Some((before, was)) = before.and_then(|line| Some((line, line.names()?))) else {
        return say(match names.len() {
            0 => format!("{lead} could see no skills"),
            1 => format!("{lead} could see a skill"),
            count => format!("{lead} could see {count} skills"),
        });
    };
    let added: Vec<String> = (names.iter())
        .filter(|name| !was.contains(name))
        .cloned()
        .collect();
    let mut removed: Vec<String> = Vec::new();
    for name in &was {
        if !names.contains(name) && !removed.contains(name) {
            removed.push(name.clone());
        }
    }
    removed.sort_by(|a, b| js::by_units(a, b));
    if added.is_empty() && removed.is_empty() {
        // The same names, perhaps spelled otherwise (a path): the line the thread shows keeps what this session says.
        let now = Json::List(shown.clone());
        let same = before.content.get("skills").map(Json::canonical) == Some(now.canonical());
        if !same {
            let mut content = before.content.clone();
            content.set("skills", now);
            update_item(writing, &at.project_id, &before.id, &content)?;
        }
        // Where the names are as the line before said, this session has nothing to add: its own line, if it made one, goes
        // quiet.
        if let Some(own) = own.filter(|own| !own.hidden()) {
            let mut content = base();
            if let Some(title) = own.content.get("title") {
                content.set("title", title.clone());
            }
            content.set("hidden", true);
            update_item(writing, &at.project_id, &own.id, &content)?;
        }
        return Ok(());
    }
    let sees = (!added.is_empty()).then(|| format!("can now also see {}", names_of(&added)));
    let lost = (!removed.is_empty()).then(|| format!("no longer sees {}", names_of(&removed)));
    let changed: Vec<String> = sees.into_iter().chain(lost).collect();
    say(format!("{lead} {}", changed.join(" and ")))
}
