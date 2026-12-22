//! What the finder lists (`features/finder/entries.ts`): each search document, the places and the commands, and a
//! thread's files, made into entries, each with what choosing it does and what else can be done to it.
//!
//! The renderer reads the clock where it says how long ago a thing changed (`Date.now()`); here the time is given, as
//! milliseconds since the epoch (`now`).
//!
//! Three things it reads from where they aren't ported yet are given as [`Borrowed`]: the settings' sections (the
//! renderer's `sectionText`), and the keys the system draws beside a command (`modKey`, and dictation's `SHORTCUT`).

use std::collections::HashMap;

use althar_contract::{
    AttentionRequestKind, FinderQueryKind, HeardAttentionRequest, ProjectSummary, SearchDocument,
    TaskPhase, ThreadSnapshot,
};
use althar_words::words;

use super::model::{Act, Command, Context, Entry, Go, IconName, Kind, Scope, Stand, Tone};
use crate::features::settings::sections::section_title;
use crate::navigation::tabs::SETTINGS_SECTIONS;
use crate::shared::thread::parts::millis;

/// A room of a project's window, as the renderer's `Room` names it.
// kit: foundations/Room once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    Board,
    Talk,
    Artifacts,
    Automations,
    Settings,
}

impl Room {
    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Room::Talk => "talk",
            Room::Board => "board",
            Room::Automations => "automations",
            Room::Artifacts => "artifacts",
            Room::Settings => "settings",
        }
    }
}

/// One of the settings' sections, as its page names it (`sectionText`).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionText {
    pub section: String,
    pub title: String,
    pub icon: IconName,
}

/// What the entries take from where it isn't ported yet.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Borrowed {
    /// The settings' sections, in their order.
    pub sections: Vec<SectionText>,
    /// Home's key: `modKey('1')`.
    pub home_key: String,
    /// New project's key: `modKey('N')`.
    pub new_project_key: String,
    /// Plan usage's key: `modKey('U')`.
    pub usage_key: String,
    /// Dictation's key: `SHORTCUT`.
    pub dictate_key: String,
}

/// Every section of the settings, in the order its addresses name them, as the entries list them (`sectionText`).
pub fn settings_sections() -> Vec<SectionText> {
    SETTINGS_SECTIONS
        .into_iter()
        .map(|section| SectionText {
            section: section.to_owned(),
            title: section_title(section),
            icon: match section {
                "account" => IconName::Session,
                "agents" => IconName::Agents,
                "mcp-servers" => IconName::Plug,
                "skills" => IconName::Knowledge,
                "instructions" => IconName::Pencil,
                "code-hosts" => IconName::Branch,
                "tasks" => IconName::Work,
                "pull-requests" => IconName::Pr,
                "computers" => IconName::Worker,
                "this-mac" => IconName::Load,
                "notifications" => IconName::Bell,
                "appearance" => IconName::Image,
                "editor-and-browser" => IconName::File,
                _ => IconName::Down,
            },
        })
        .collect()
}

/// The states an issue's tracker names that are finished with.
const FINISHED: [&str; 3] = ["Merged", "Done", "Abandoned"];

fn stand(word: &str, tone: Tone, over: Option<bool>) -> Stand {
    Stand {
        word: word.to_owned(),
        tone,
        over,
    }
}

/// Where a row stands: a task's or pull request's state in the app's words, an issue's in its tracker's own.
fn stand_of(doc: &SearchDocument) -> Option<Stand> {
    let said = &words().app.projects.finder_entries.stands;
    if doc.kind == FinderQueryKind::Issue {
        return if doc.state.is_empty() {
            None
        } else {
            Some(stand(
                &doc.state,
                Tone::Quiet,
                FINISHED.contains(&doc.state.as_str()).then_some(true),
            ))
        };
    }
    Some(match doc.state.as_str() {
        "running" => stand(said.running, Tone::Live, None),
        "waiting" => stand(said.waiting, Tone::Signal, None),
        "ready" => stand(said.ready, Tone::Signal, None),
        "planned" => stand(said.planned, Tone::Quiet, None),
        "held" => stand(said.held, Tone::Quiet, None),
        "stopped" => stand(said.stopped, Tone::Quiet, None),
        "kept" => stand(said.kept, Tone::Quiet, None),
        "done" => stand(said.done, Tone::Quiet, Some(true)),
        "abandoned" => stand(said.abandoned, Tone::Quiet, Some(true)),
        "open" => stand(said.open, Tone::Quiet, None),
        "draft" => stand(said.draft, Tone::Quiet, None),
        "merged" => stand(said.merged, Tone::Quiet, Some(true)),
        "closed" => stand(said.closed, Tone::Quiet, None),
        _ => return None,
    })
}

fn kind_of(kind: FinderQueryKind) -> Kind {
    match kind {
        FinderQueryKind::Task => Kind::Task,
        FinderQueryKind::Pull => Kind::Pull,
        FinderQueryKind::Issue => Kind::Issue,
        FinderQueryKind::Conversation => Kind::Conversation,
        FinderQueryKind::Said => Kind::Said,
        FinderQueryKind::Note => Kind::Note,
    }
}

fn act(id: &str, title: &str, icon: IconName, go: Go) -> Act {
    Act {
        id: id.to_owned(),
        title: title.to_owned(),
        icon,
        go,
        shortcut: None,
        danger: None,
    }
}

/// Stable identities for opening, folding a linked item into its task, and usage.
fn document_entry(doc: &SearchDocument, projects: &[ProjectSummary], now: f64) -> Entry {
    let text = &words().app.projects.finder_entries;
    let project = projects.iter().find(|one| one.id == doc.project_id);
    let kind = kind_of(doc.kind);
    let go = if kind == Kind::Note {
        Go::Project {
            project: doc.project_id.clone(),
            room: Some(Room::Settings.as_str().to_owned()),
            section: Some("notes".to_owned()),
            at: None,
            thread_id: None,
        }
    } else if kind == Kind::Conversation || doc.task_id.is_none() {
        let (at, thread_id) = match (&doc.item_id, &doc.thread_id) {
            (Some(item), Some(thread)) => (Some(item.clone()), Some(thread.clone())),
            _ => (None, None),
        };
        Go::Project {
            project: doc.project_id.clone(),
            room: Some(Room::Talk.as_str().to_owned()),
            section: None,
            at,
            thread_id,
        }
    } else {
        Go::Task {
            slug: doc.thread_id.clone().unwrap_or_default(),
            at: doc.item_id.clone(),
        }
    };
    let mut acts = vec![act(
        "open",
        if kind == Kind::Said {
            text.open_here
        } else {
            text.open
        },
        IconName::Arrow,
        go.clone(),
    )];
    if let Some(url) = &doc.url {
        acts.push(act(
            "host",
            text.open_on_host,
            IconName::External,
            Go::External { url: url.clone() },
        ));
    }
    acts.push(act(
        "copy",
        text.copy,
        IconName::Copy,
        Go::Copy {
            text: doc.url.clone().unwrap_or_else(|| {
                if kind == Kind::Task {
                    doc.r#ref.clone()
                } else {
                    doc.title.clone()
                }
            }),
        },
    ));
    if kind == Kind::Task && doc.state == "running" {
        let mut stop = act(
            "stop",
            text.stop,
            IconName::Stop,
            Go::Command {
                command: Command::Stop,
                task_id: doc.task_id.clone(),
            },
        );
        stop.danger = Some(true);
        acts.push(stop);
    }
    if kind == Kind::Task && doc.state == "stopped" {
        acts.push(act(
            "resume",
            text.resume,
            IconName::Play,
            Go::Command {
                command: Command::Resume,
                task_id: doc.task_id.clone(),
            },
        ));
    }
    let mut entry = Entry::new(
        &doc.id,
        kind,
        &doc.title,
        match kind {
            Kind::Task => IconName::Work,
            Kind::Pull => IconName::Pr,
            Kind::Issue => IconName::Issues,
            Kind::Note => IconName::Quote,
            _ => IconName::Comment,
        },
        go,
    );
    entry.body = Some(doc.body.clone());
    entry.project = Some(doc.project_id.clone());
    entry.project_name = Some(project.map_or_else(String::new, |one| one.name.clone()));
    entry.place = Some(
        doc.task_id
            .clone()
            .unwrap_or_else(|| format!("conversation:{}", doc.project_id)),
    );
    entry.keys = Some(if doc.r#ref.is_empty() {
        Vec::new()
    } else {
        vec![doc.r#ref.clone()]
    });
    entry.also = Some(doc.r#ref.clone());
    entry.facts = Some(if matches!(kind, Kind::Said | Kind::Pull | Kind::Issue) {
        vec![doc.r#ref.clone()]
    } else {
        Vec::new()
    });
    // `Math.max(0, …)` of an instant that isn't one is not a number either.
    let minutes = (now - millis(&doc.changed_at)) / 60000.0;
    entry.ago = Some(if minutes.is_nan() {
        minutes
    } else {
        minutes.max(0.0)
    });
    entry.stand = stand_of(doc);
    entry.acts = Some(acts);
    entry
}

/// Actions use the same runtime snapshot and ids as the task screen.
pub fn with_task_actions(entries: Vec<Entry>, snapshot: Option<&ThreadSnapshot>) -> Vec<Entry> {
    let Some(snapshot) = snapshot else {
        return entries;
    };
    let text = &words().app.projects.finder_entries;
    let task = &snapshot.task;
    entries
        .into_iter()
        .map(|mut entry| {
            if entry.kind != Kind::Task || entry.place.as_deref() != Some(task.id.as_str()) {
                return entry;
            }
            let mut acts: Vec<Act> = Vec::new();
            for call in &snapshot.attention {
                if let HeardAttentionRequest::AttentionRequest(call) = call
                    && call.kind == AttentionRequestKind::Permission
                {
                    acts.push(act(
                        &format!("allow:{}", call.id),
                        &text.allow(call.command.as_deref().unwrap_or(&call.title)),
                        IconName::Check,
                        Go::Allow {
                            attention_id: call.id.clone(),
                        },
                    ));
                }
            }
            if task.phase == Some(TaskPhase::Ready) || task.mergeable.is_some() {
                for change in &task.changes {
                    if change.state == althar_contract::ChangeSummaryState::Open
                        && change.queued != Some(true)
                        && let Some(head) = &change.head
                    {
                        acts.push(act(
                            &format!("merge:{}", change.url),
                            &text.merge(&format!("{}{}", change.prefix, change.number.get())),
                            IconName::After,
                            Go::Merge {
                                task_id: task.id.clone(),
                                head: head.clone(),
                                url: change.url.clone(),
                            },
                        ));
                    }
                }
            }
            for (action, tag) in [
                (althar_contract::TaskAction::Stop, Command::Stop),
                (althar_contract::TaskAction::Resume, Command::Resume),
            ] {
                if task.actions.contains(&action) {
                    let stop = action == althar_contract::TaskAction::Stop;
                    let mut one = act(
                        action.as_str(),
                        if stop { text.stop } else { text.resume },
                        if stop { IconName::Stop } else { IconName::Play },
                        Go::Command {
                            command: tag,
                            task_id: Some(task.id.clone()),
                        },
                    );
                    one.danger = Some(stop);
                    acts.push(one);
                }
            }
            acts.extend(
                entry
                    .acts
                    .take()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|one| one.id != "stop" && one.id != "resume"),
            );
            entry.acts = Some(acts);
            entry
        })
        .collect()
}

/// The last part of a path: what follows its last `/`.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn entries_for(
    documents: &[SearchDocument],
    projects: &[ProjectSummary],
    context: &Context,
    files: &[String],
    file_thread: Option<&str>,
    borrowed: &Borrowed,
    now: f64,
) -> Vec<Entry> {
    let text = &words().app.projects.finder_entries;
    let docs: Vec<Entry> = documents
        .iter()
        .map(|doc| document_entry(doc, projects, now))
        .collect();
    // Keep one task result for its linked records, searchable by every linked key.
    let mut linked: HashMap<&str, Vec<&SearchDocument>> = HashMap::new();
    for doc in documents {
        if matches!(doc.kind, FinderQueryKind::Pull | FinderQueryKind::Issue)
            && let Some(task) = &doc.task_id
        {
            linked.entry(task.as_str()).or_default().push(doc);
        }
    }
    let entries: Vec<Entry> = docs
        .into_iter()
        .map(|mut entry| {
            if entry.kind == Kind::Task {
                let own: &[&SearchDocument] = entry
                    .place
                    .as_deref()
                    .and_then(|place| linked.get(place))
                    .map_or(&[], Vec::as_slice);
                let mut keys = entry.keys.take().unwrap_or_default();
                keys.extend(own.iter().map(|one| one.r#ref.clone()));
                entry.keys = Some(keys);
                entry.facts = Some(own.iter().map(|one| one.r#ref.clone()).collect());
                let mut also = vec![entry.also.take().unwrap_or_default()];
                also.extend(own.iter().map(|one| format!("{} {}", one.r#ref, one.title)));
                entry.also = Some(also.join(" "));
            }
            entry
        })
        .collect();
    let project = context
        .project
        .as_ref()
        .and_then(|id| projects.iter().find(|one| &one.id == id));
    let mut places: Vec<Entry> = Vec::new();
    let mut home = Entry::new(
        "place:home",
        Kind::Place,
        text.home,
        IconName::Work,
        Go::Home,
    );
    home.scope = Some(Scope::App);
    home.shortcut = Some(borrowed.home_key.clone());
    places.push(home);
    for one in projects {
        let mut place = Entry::new(
            &format!("project:{}", one.id),
            Kind::Place,
            &one.name,
            IconName::Folder,
            Go::Project {
                project: one.id.clone(),
                room: None,
                section: None,
                at: None,
                thread_id: None,
            },
        );
        place.project = Some(one.id.clone());
        place.project_name = Some(one.name.clone());
        places.push(place);
    }
    for about in &borrowed.sections {
        let mut place = Entry::new(
            &format!("settings:{}", about.section),
            Kind::Place,
            &about.title,
            about.icon,
            Go::Settings {
                section: about.section.clone(),
            },
        );
        place.also = Some(text.settings_keywords.to_owned());
        place.facts = Some(vec![text.settings.to_owned()]);
        place.scope = Some(Scope::App);
        places.push(place);
    }
    for (id, title, icon, key, command, also) in [
        (
            "command:new-project",
            text.new_project,
            IconName::Plus,
            &borrowed.new_project_key,
            Command::NewProject,
            None,
        ),
        (
            "command:usage",
            text.plan_usage,
            IconName::Load,
            &borrowed.usage_key,
            Command::Usage,
            None,
        ),
        (
            "command:dictate",
            text.dictate,
            IconName::Mic,
            &borrowed.dictate_key,
            Command::Dictate,
            Some(text.dictate_keywords),
        ),
    ] {
        let mut action = Entry::new(
            id,
            Kind::Action,
            title,
            icon,
            Go::Command {
                command,
                task_id: None,
            },
        );
        action.also = also.map(str::to_owned);
        action.shortcut = Some(key.clone());
        action.scope = Some(Scope::App);
        places.push(action);
    }
    if let Some(project) = project {
        for (room, title, icon) in [
            (Room::Board, text.board, IconName::List),
            (Room::Talk, text.conversation, IconName::Comment),
            (Room::Artifacts, text.artifacts, IconName::Canvas),
            (Room::Automations, text.automations, IconName::Automation),
            (Room::Settings, text.project_settings, IconName::Gear),
        ] {
            let mut place = Entry::new(
                &format!("place:{}:{}", project.id, room.as_str()),
                Kind::Place,
                title,
                icon,
                Go::Project {
                    project: project.id.clone(),
                    room: Some(room.as_str().to_owned()),
                    section: None,
                    at: None,
                    thread_id: None,
                },
            );
            place.project = Some(project.id.clone());
            place.project_name = Some(project.name.clone());
            place.scope = Some(Scope::Project);
            places.push(place);
        }
        let mut ask = Entry::new(
            "command:ask",
            Kind::Action,
            text.ask,
            IconName::Comment,
            Go::Ask {
                project: project.id.clone(),
                text: String::new(),
            },
        );
        ask.scope = Some(Scope::Project);
        places.push(ask);
    }
    let task = entries
        .iter()
        .find(|one| one.kind == Kind::Task && context.task.is_some() && one.place == context.task);
    let task_actions: Vec<Entry> = task
        .map(|task| {
            task.acts
                .iter()
                .flatten()
                .filter(|one| one.id != "open" && one.id != "copy")
                .map(|one| {
                    let mut action = Entry::new(
                        &format!("action:{}:{}", task.id, one.id),
                        Kind::Action,
                        &one.title,
                        one.icon,
                        one.go.clone(),
                    );
                    action.shortcut = one.shortcut.clone();
                    action.danger = one.danger;
                    action.scope = Some(Scope::Task);
                    action.project = task.project.clone();
                    action.project_name = task.project_name.clone();
                    action
                })
                .collect()
        })
        .unwrap_or_default();
    let mut out = entries;
    out.extend(places);
    out.extend(task_actions);
    if let Some(thread) = file_thread {
        for path in files {
            let go = Go::File {
                thread_id: thread.to_owned(),
                path: path.clone(),
            };
            let mut file = Entry::new(
                &format!("file:{thread}:{path}"),
                Kind::File,
                file_name(path),
                IconName::File,
                go.clone(),
            );
            file.also = Some(path.clone());
            file.project = context.project.clone();
            file.project_name = project.map(|one| one.name.clone());
            file.facts = Some(vec![path.clone()]);
            file.acts = Some(vec![
                act("open", text.open_in_editor, IconName::External, go),
                act(
                    "copy",
                    text.copy_path,
                    IconName::Copy,
                    Go::Copy { text: path.clone() },
                ),
            ]);
            out.push(file);
        }
    }
    out
}
