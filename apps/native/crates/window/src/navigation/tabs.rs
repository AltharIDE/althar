//! The window's tabs, worked out (the renderer's `features/tabs/tabs.ts` and `store.ts`): which projects have one, where
//! in each the person last was, which view each was last on, and the settings' tab, kept between launches under
//! `althar.tabs` as the renderer kept them, so a window moved from Electron opens on the tabs it had. The home has the
//! first tab; Althar's settings have one beside it while they are open, kept on the section they were last on; every
//! other place belongs to a project. A task's address names only its thread, so its project is learnt as the task is
//! read ([`Tabs::visit`]).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use althar_contract::ProjectSummary;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::place::{At, Place, ROOMS};
use crate::state::Saved;

/// Where the tabs are kept, as the renderer kept them.
pub const STORED: &str = "althar.tabs";

/// How many visited threads' projects are kept.
pub const THREADS_KEPT: usize = 200;

/// Althar's settings' sections, by the ids their addresses name (the contract's `SETTINGS_SECTIONS`).
pub const SETTINGS_SECTIONS: [&str; 14] = [
    "account",
    "agents",
    "mcp-servers",
    "skills",
    "instructions",
    "code-hosts",
    "tasks",
    "pull-requests",
    "computers",
    "this-mac",
    "notifications",
    "appearance",
    "editor-and-browser",
    "about",
];

/// The section the settings open on where none is asked (`FIRST_SECTION`).
pub const FIRST_SECTION: &str = "agents";

/// The section an address of Althar's settings names, an old one included (`settingsSectionOf`): the sections that were
/// merged or split land where their settings went.
pub fn settings_section_of(id: &str) -> Option<&'static str> {
    if let Some(section) = SETTINGS_SECTIONS.iter().find(|section| **section == id) {
        return Some(section);
    }
    match id {
        "plans-and-reviews" | "new-projects" => Some("tasks"),
        "reviews" => Some("pull-requests"),
        "editor" | "browser" => Some("editor-and-browser"),
        "dictation" => Some("this-mac"),
        _ => None,
    }
}

/// Where in a project its tab was last: the project, on the view it was last on, or one of its tasks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TabPlace {
    Project,
    Thread {
        #[serde(rename = "threadId")]
        thread_id: String,
    },
}

/// Where the window is, as the tabs see it: a new project has a tab of its own, and so do the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    Home,
    New,
    Settings {
        section: String,
    },
    Project {
        project_id: String,
        place: TabPlace,
    },
    Thread {
        thread_id: String,
    },
    /// A page in a tab of its own, by its owner (ADR-100).
    Page {
        owner: String,
    },
    /// Althar's own page: what's new, and what's coming next.
    Althar,
}

/// What a window keeps between launches: its projects' tabs in order, where in each it was, the view each was last on,
/// and the settings' tab.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Kept {
    /// Home is shown unless dismissed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home: Option<bool>,
    pub open: Vec<String>,
    pub places: BTreeMap<String, TabPlace>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub rooms: BTreeMap<String, String>,
    /// The settings have a tab, on this section; none while they are closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<String>,
}

/// Where the window is, from where it is (`whereOf`). The window's places are read from their addresses already
/// ([`Place::parse`]); a section the settings don't have is their first.
pub fn where_of(at: &At) -> Where {
    match at {
        At::Home { .. } => Where::Home,
        At::New => Where::New,
        At::Project { project_id, .. } => Where::Project {
            project_id: project_id.clone(),
            place: TabPlace::Project,
        },
        At::Thread { thread_id } => Where::Thread {
            thread_id: thread_id.clone(),
        },
        At::Settings { section, .. } => Where::Settings {
            section: settings_section_of(section)
                .unwrap_or(FIRST_SECTION)
                .to_owned(),
        },
        At::Page { owner } => Where::Page {
            owner: owner.clone(),
        },
        At::Althar => Where::Althar,
    }
}

/// Where the window is, from its address; the home for an address that is no place.
pub fn where_of_address(address: &str) -> Where {
    Place::parse(address)
        .map(|place| where_of(&place.at))
        .unwrap_or(Where::Home)
}

/// The projects whose tabs stay, for [`Tabs::seed`]: those there are, and the one the window is on (`current`), which a
/// list read before it was made, or brought back, doesn't have yet.
pub fn staying(projects: &[ProjectSummary], current: Option<&str>) -> BTreeSet<String> {
    let there = projects.iter().map(|project| project.id.as_str());
    there.chain(current).map(str::to_owned).collect()
}

/// The tabs a window opens with before it has kept any: the projects where work runs or something waits on the person,
/// else the one worked in last.
pub fn first_open(projects: &[ProjectSummary]) -> Vec<String> {
    let busy: Vec<String> = projects
        .iter()
        .filter(|project| project.working.0 > 0.0 || project.yours.0 > 0.0)
        .map(|project| project.id.clone())
        .collect();
    if !busy.is_empty() {
        return busy;
    }
    projects
        .iter()
        .filter(|project| project.last_work_at.is_some())
        // The first of those worked in last, as a stable sort keeps them.
        .rev()
        .max_by(|a, b| a.last_work_at.cmp(&b.last_work_at))
        .map(|project| vec![project.id.clone()])
        .unwrap_or_default()
}

/// Which tab has the window once one closes: the one after it, else the one before, else the home (none).
pub fn after_closing(open: &[String], id: &str) -> Option<String> {
    let at = open.iter().position(|one| one == id).unwrap_or(0);
    let rest: Vec<&String> = open.iter().filter(|one| *one != id).collect();
    if rest.is_empty() {
        return None;
    }
    Some(rest[at.min(rest.len() - 1)].clone())
}

/// The tab ⌘ and a number goes to: 1 is the home, 2 to 8 the projects in order, 9 the last (`Some(None)` is the home,
/// `None` no tab).
pub fn by_number(open: &[String], n: usize, home: bool) -> Option<Option<String>> {
    if home && n == 1 {
        return Some(None);
    }
    if n == 9 {
        return open.last().cloned().map(Some);
    }
    let at = n.checked_sub(if home { 2 } else { 1 })?;
    open.get(at).cloned().map(Some)
}

/// The tab before or after the one with the window, round the ends, the home among them (none).
pub fn beside(open: &[String], current: Option<&str>, step: isize, home: bool) -> Option<String> {
    let mut all: Vec<Option<&str>> = Vec::new();
    if home {
        all.push(None);
    }
    all.extend(open.iter().map(|one| Some(one.as_str())));
    if all.is_empty() {
        return None;
    }
    let len = all.len() as isize;
    let at = all
        .iter()
        .position(|one| *one == current)
        .map(|at| at as isize)
        .unwrap_or(-1);
    let next = (at + step + len).rem_euclid(len) as usize;
    all[next].map(str::to_owned)
}

/// What storage kept, as far as it reads; none where it doesn't (`keptFrom`).
pub fn kept_from(raw: Option<&str>) -> Option<Kept> {
    let parsed: Value = serde_json::from_str(raw?).ok()?;
    let object = parsed.as_object()?;
    let open = object
        .get("open")?
        .as_array()?
        .iter()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect();
    let places = object
        .get("places")
        .and_then(Value::as_object)
        .map(|places| {
            places
                .iter()
                .filter_map(|(id, place)| Some((id.clone(), place_of(place)?)))
                .collect()
        })
        .unwrap_or_default();
    let rooms = object
        .get("rooms")
        .and_then(Value::as_object)
        .map(|rooms| {
            rooms
                .iter()
                .filter_map(|(id, room)| {
                    let room = room.as_str()?;
                    ROOMS.contains(&room).then(|| (id.clone(), room.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    // A section that was moved or merged is kept as where its settings went.
    let settings = object
        .get("settings")
        .and_then(Value::as_str)
        .and_then(settings_section_of)
        .map(str::to_owned);
    let home = object.get("home").and_then(Value::as_bool);
    Some(Kept {
        home,
        open,
        places,
        rooms,
        settings,
    })
}

fn place_of(value: &Value) -> Option<TabPlace> {
    // A project's rules and repositories were places of their own before they were sections of its settings: the
    // project now.
    match value.get("kind")?.as_str()? {
        "project" => Some(TabPlace::Project),
        "thread" => Some(TabPlace::Thread {
            thread_id: value.get("threadId")?.as_str()?.to_owned(),
        }),
        _ => None,
    }
}

/// Going into a project gives it a tab, at the end, and keeps where in it the window is.
pub fn arrived(kept: &Kept, project_id: &str, place: TabPlace) -> Kept {
    let mut next = kept.clone();
    if !next.open.iter().any(|id| id == project_id) {
        next.open.push(project_id.to_owned());
    }
    next.places.insert(project_id.to_owned(), place);
    next
}

/// The view a project was last on, to open on again.
pub fn viewed(kept: &Kept, project_id: &str, room: &str) -> Kept {
    let mut next = kept.clone();
    next.rooms.insert(project_id.to_owned(), room.to_owned());
    next
}

/// A tab closes, and forgets where it was.
pub fn closed(kept: &Kept, project_id: &str) -> Kept {
    let mut next = kept.clone();
    next.open.retain(|id| id != project_id);
    next.places.remove(project_id);
    next
}

/// The home's tab closes, until it is opened again.
pub fn home_dismissed(kept: &Kept) -> Kept {
    Kept {
        home: Some(false),
        ..kept.clone()
    }
}

/// The home's tab is opened again; one never dismissed is as it was.
pub fn home_opened(kept: &Kept) -> Kept {
    Kept {
        home: kept.home.map(|_| true),
        ..kept.clone()
    }
}

/// Going into the settings gives them a tab, beside the home's, and keeps which section they are on.
pub fn settings_on(kept: &Kept, section: &str) -> Kept {
    Kept {
        settings: Some(section.to_owned()),
        ..kept.clone()
    }
}

/// The settings' tab closes, and forgets its section.
pub fn settings_closed(kept: &Kept) -> Kept {
    Kept {
        settings: None,
        ..kept.clone()
    }
}

/// A tab moves: before another's, or to the end (`None`, or a tab that isn't open). Only the projects' tabs are
/// ordered; the home's stays first. What is no move gives what was kept back as it was.
pub fn moved(kept: &Kept, project_id: &str, before: Option<&str>) -> Kept {
    if !kept.open.iter().any(|id| id == project_id) {
        return kept.clone();
    }
    let mut open: Vec<String> = kept
        .open
        .iter()
        .filter(|id| *id != project_id)
        .cloned()
        .collect();
    match before.and_then(|before| open.iter().position(|id| id == before)) {
        Some(at) => open.insert(at, project_id.to_owned()),
        None => open.push(project_id.to_owned()),
    }
    Kept {
        open,
        ..kept.clone()
    }
}

/// What the tabs hold: what is kept, which project each task read is in, and views chosen before anything was kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabsState {
    /// None until storage has something, or the window has chosen what to open first.
    pub kept: Option<Kept>,
    /// Each task read, by its thread: its project, the latest last.
    pub threads: Vec<(String, String)>,
    /// Views chosen before anything was kept, each project's last: kept once something is.
    pub pending: BTreeMap<String, String>,
}

impl TabsState {
    /// The project a task read is in.
    pub fn project_of(&self, thread_id: &str) -> Option<&str> {
        self.threads
            .iter()
            .find(|(thread, _)| thread == thread_id)
            .map(|(_, project)| project.as_str())
    }
}

type Listener = Rc<dyn Fn()>;

struct Inner {
    state: RefCell<TabsState>,
    saved: Saved,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next: RefCell<u64>,
}

/// The window's tabs (`tabsStoreOf`): one for every part of the window, kept in what the window keeps. Clones are the
/// same.
#[derive(Clone)]
pub struct Tabs {
    inner: Rc<Inner>,
}

impl Tabs {
    /// The tabs as `saved` kept them.
    pub fn new(saved: Saved) -> Tabs {
        let kept = kept_from(saved.get(STORED).as_deref());
        Tabs {
            inner: Rc::new(Inner {
                state: RefCell::new(TabsState {
                    kept,
                    ..TabsState::default()
                }),
                saved,
                listeners: RefCell::new(Vec::new()),
                next: RefCell::new(0),
            }),
        }
    }

    /// What they hold, as it stands.
    pub fn get(&self) -> TabsState {
        self.inner.state.borrow().clone()
    }

    /// What is kept, as it stands.
    pub fn kept(&self) -> Option<Kept> {
        self.inner.state.borrow().kept.clone()
    }

    /// Hears each change, until the id given is let go.
    pub fn listen(&self, listener: impl Fn() + 'static) -> u64 {
        let mut next = self.inner.next.borrow_mut();
        *next += 1;
        self.inner
            .listeners
            .borrow_mut()
            .push((*next, Rc::new(listener)));
        *next
    }

    pub fn unlisten(&self, id: u64) {
        self.inner
            .listeners
            .borrow_mut()
            .retain(|(one, _)| *one != id);
    }

    fn set(&self, change: impl FnOnce(&mut TabsState)) {
        change(&mut self.inner.state.borrow_mut());
        let listeners: Vec<Listener> = self
            .inner
            .listeners
            .borrow()
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener();
        }
    }

    fn keep(&self, kept: Kept) {
        self.inner.saved.set_json(STORED, &kept);
        self.set(|state| state.kept = Some(kept));
    }

    /// What opens before anything was kept, or when none of what was kept is a project any more: projects removed since
    /// are forgotten.
    pub fn seed(&self, open: Vec<String>, known: &BTreeSet<String>) {
        let (kept, pending) = {
            let state = self.inner.state.borrow();
            (state.kept.clone(), state.pending.clone())
        };
        let Some(kept) = kept else {
            return self.keep(Kept {
                open,
                rooms: pending,
                ..Kept::default()
            });
        };
        let left: Vec<String> = kept
            .open
            .iter()
            .filter(|id| known.contains(*id))
            .cloned()
            .collect();
        if left.len() == kept.open.len() {
            return;
        }
        let rooms = kept
            .rooms
            .iter()
            .filter(|(id, _)| known.contains(*id))
            .map(|(id, room)| (id.clone(), room.clone()))
            .collect();
        let next = if left.is_empty() {
            Kept {
                open,
                places: BTreeMap::new(),
                rooms,
                ..kept
            }
        } else {
            Kept {
                places: kept
                    .places
                    .iter()
                    .filter(|(id, _)| known.contains(*id))
                    .map(|(id, place)| (id.clone(), place.clone()))
                    .collect(),
                open: left,
                rooms,
                ..kept
            }
        };
        self.keep(next);
    }

    /// Changes what is kept, once something is.
    pub fn change(&self, next: impl FnOnce(&Kept) -> Kept) {
        let kept = self.inner.state.borrow().kept.clone();
        if let Some(kept) = kept {
            let changed = next(&kept);
            if changed != kept {
                self.keep(changed);
            }
        }
    }

    /// A task was read: which project it is in.
    pub fn visit(&self, thread_id: &str, project_id: &str) {
        if self.inner.state.borrow().project_of(thread_id) == Some(project_id) {
            return;
        }
        self.set(|state| {
            // The threads visited last: one for every thread ever opened would grow for as long as the window is open.
            state.threads.retain(|(thread, _)| thread != thread_id);
            let over = (state.threads.len() + 1).saturating_sub(THREADS_KEPT);
            state.threads.drain(..over);
            state
                .threads
                .push((thread_id.to_owned(), project_id.to_owned()));
        });
    }

    /// A project is on a view: it opens on it again, from a tab or back from a task.
    pub fn view(&self, project_id: &str, room: &str) {
        let kept = self.inner.state.borrow().kept.clone();
        match kept {
            None => self.set(|state| {
                state.pending.insert(project_id.to_owned(), room.to_owned());
            }),
            Some(kept) => {
                if kept.rooms.get(project_id).map(String::as_str) != Some(room) {
                    self.keep(viewed(&kept, project_id, room));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn kept(open: &[&str]) -> Kept {
        Kept {
            open: ids(open),
            ..Kept::default()
        }
    }

    fn project(id: &str, working: f64, yours: f64, last_work_at: Option<&str>) -> ProjectSummary {
        let project: ProjectSummary = serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "slug": id, "ink": "teal", "lastWorkAt": last_work_at,
            "repositories": [], "repository": null, "rotateAccounts": false, "running": 0, "tasks": 0,
            "usageLimit": "move", "working": working, "yours": yours, "worktrees": null,
            "coordinatorThreadId": null, "onlyAccounts": null,
        }))
        .unwrap_or_else(|failed| panic!("a project summary: {failed}"));
        project
    }

    #[test]
    fn validates_persisted_visibility_and_numbers_only_visible_tabs() {
        assert_eq!(
            kept_from(Some(r#"{"open":[],"home":false}"#)).unwrap().home,
            Some(false)
        );
        assert_eq!(
            kept_from(Some(r#"{"open":[],"home":"false"}"#))
                .unwrap()
                .home,
            None
        );
        assert_eq!(
            by_number(&ids(&["a", "b"]), 1, false),
            Some(Some("a".to_owned()))
        );
        assert_eq!(
            beside(&ids(&["a", "b"]), Some("b"), 1, false),
            Some("a".to_owned())
        );
    }

    #[test]
    fn moves_a_projects_tab_before_anothers_or_to_the_end_and_leaves_what_is_not_a_move_alone() {
        let three = kept(&["a", "b", "c"]);
        assert_eq!(moved(&three, "c", Some("a")).open, ids(&["c", "a", "b"]));
        assert_eq!(moved(&three, "a", Some("c")).open, ids(&["b", "a", "c"]));
        assert_eq!(moved(&three, "a", None).open, ids(&["b", "c", "a"]));
        // Before a tab that isn't open (a project still being made) is the end.
        assert_eq!(moved(&three, "a", Some("new")).open, ids(&["b", "c", "a"]));
        assert_eq!(moved(&three, "a", Some("b")), three);
        assert_eq!(moved(&three, "x", Some("a")), three);
    }

    #[test]
    fn reads_where_the_window_is_from_its_address() {
        assert_eq!(where_of_address("/"), Where::Home);
        assert_eq!(where_of_address("/settings"), Where::Home);
        assert_eq!(where_of_address("/new"), Where::New);
        assert_eq!(
            where_of_address("/projects/p%201"),
            Where::Project {
                project_id: "p 1".into(),
                place: TabPlace::Project
            }
        );
        // A project's rules and repositories are sections of its settings now, not places of their own.
        assert_eq!(where_of_address("/projects/p1/rules"), Where::Home);
        assert_eq!(where_of_address("/projects/p1/other"), Where::Home);
        assert_eq!(
            where_of_address("/threads/th1"),
            Where::Thread {
                thread_id: "th1".into()
            }
        );
    }

    #[test]
    fn opens_the_busy_projects_first_else_the_one_worked_in_last() {
        let halyard = project("p1", 0.0, 2.0, Some("2026-10-02T00:00:00.000Z"));
        let tessera = project("p2", 0.0, 0.0, Some("2026-10-03T00:00:00.000Z"));
        let busy = project("p3", 1.0, 0.0, None);
        assert_eq!(
            first_open(&[halyard.clone(), tessera, busy]),
            ids(&["p1", "p3"])
        );
        let idle = |id: &str, at: Option<&str>| project(id, 0.0, 0.0, at);
        assert_eq!(
            first_open(&[
                idle("old", Some("2026-09-01T00:00:00.000Z")),
                idle("recent", Some("2026-10-01T00:00:00.000Z")),
                idle("p1", None)
            ]),
            ids(&["recent"])
        );
        assert_eq!(first_open(&[idle("p1", None)]), Vec::<String>::new());
    }

    #[test]
    fn finds_the_next_tab_on_closing_by_number_and_beside() {
        let abc = ids(&["a", "b", "c"]);
        assert_eq!(after_closing(&abc, "b").as_deref(), Some("c"));
        assert_eq!(after_closing(&abc, "c").as_deref(), Some("b"));
        assert_eq!(after_closing(&ids(&["a"]), "a"), None);
        let ab = ids(&["a", "b"]);
        assert_eq!(
            [1, 2, 3, 4, 9].map(|n| by_number(&ab, n, true)),
            [
                Some(None),
                Some(Some("a".to_owned())),
                Some(Some("b".to_owned())),
                None,
                Some(Some("b".to_owned()))
            ]
        );
        assert_eq!(by_number(&[], 9, true), None);
        assert_eq!(
            [
                beside(&ab, Some("b"), 1, true),
                beside(&ab, None, -1, true),
                beside(&ab, Some("a"), -1, true)
            ],
            [None, Some("b".to_owned()), None]
        );
    }

    #[test]
    fn keeps_what_storage_held_as_far_as_it_reads() {
        assert_eq!(kept_from(None), None);
        assert_eq!(kept_from(Some("not json")), None);
        assert_eq!(kept_from(Some(r#"{"open":"p1"}"#)), None);
        let read = kept_from(Some(
            r#"{"open":["p1",2],"places":{"p1":{"kind":"thread","threadId":"t"},"p2":{"kind":"bad"},"p3":"x","p4":{"kind":"thread"}}}"#,
        ))
        .unwrap();
        assert_eq!(read.open, ids(&["p1"]));
        assert_eq!(
            read.places,
            BTreeMap::from([(
                "p1".to_owned(),
                TabPlace::Thread {
                    thread_id: "t".into()
                }
            )])
        );
        assert_eq!(kept_from(Some(r#"{"open":[]}"#)), Some(Kept::default()));
        let rooms = kept_from(Some(
            r#"{"open":[],"rooms":{"p1":"board","p2":"kitchen","p3":3}}"#,
        ))
        .unwrap();
        assert_eq!(
            rooms.rooms,
            BTreeMap::from([("p1".to_owned(), "board".to_owned())])
        );
        // What is kept is written back as the renderer wrote it.
        assert_eq!(
            serde_json::to_string(&rooms).unwrap(),
            r#"{"open":[],"places":{},"rooms":{"p1":"board"}}"#
        );
    }

    #[test]
    fn reads_the_settings_tab_from_its_address_a_section_it_doesnt_have_as_their_first_and_keeps_one_it_knows()
     {
        assert_eq!(
            where_of_address("/settings/this-mac"),
            Where::Settings {
                section: "this-mac".into()
            }
        );
        assert_eq!(
            where_of_address("/settings/mac"),
            Where::Settings {
                section: "agents".into()
            }
        );
        assert_eq!(
            kept_from(Some(r#"{"open":[],"settings":"notifications"}"#))
                .unwrap()
                .settings
                .as_deref(),
            Some("notifications")
        );
        assert_eq!(
            kept_from(Some(r#"{"open":[],"settings":"mac"}"#))
                .unwrap()
                .settings,
            None
        );
    }

    #[test]
    fn forgets_projects_removed_since_and_opens_the_busy_ones_when_none_of_what_was_kept_is_left() {
        let saved = Saved::in_memory();
        saved.set(
            STORED,
            r#"{"open":["gone","p1"],"places":{"gone":{"kind":"project"},"p1":{"kind":"project"}},"rooms":{"gone":"board"}}"#,
        );
        let tabs = Tabs::new(saved.clone());
        let known = BTreeSet::from(["p1".to_owned(), "p2".to_owned()]);
        tabs.seed(ids(&["p2"]), &known);
        assert_eq!(tabs.kept().unwrap().open, ids(&["p1"]));
        assert!(tabs.kept().unwrap().rooms.is_empty());
        tabs.seed(ids(&["p2"]), &BTreeSet::from(["p2".to_owned()]));
        assert_eq!(tabs.kept().unwrap().open, ids(&["p2"]));
        assert_eq!(
            saved.get(STORED).as_deref(),
            Some(r#"{"open":["p2"],"places":{}}"#)
        );
    }

    #[test]
    fn a_project_the_window_is_on_keeps_its_tab_until_the_list_has_it() {
        let tabs = Tabs::new(Saved::in_memory());
        tabs.seed(ids(&["p1"]), &staying(&[], Some("p1")));
        // Brought back, the window goes to it before what is read has it.
        tabs.change(|kept| arrived(kept, "back", TabPlace::Project));
        tabs.seed(ids(&["p1"]), &staying(&[], Some("back")));
        assert_eq!(tabs.kept().unwrap().open, ids(&["back"]));
        // On Home, or another, one that isn't there is forgotten.
        tabs.seed(ids(&["p1"]), &staying(&[], None));
        assert_eq!(tabs.kept().unwrap().open, ids(&["p1"]));
    }

    #[test]
    fn remembers_the_view_each_project_was_last_on_before_and_after_anything_is_kept() {
        let saved = Saved::in_memory();
        let tabs = Tabs::new(saved.clone());
        let heard = Rc::new(RefCell::new(0));
        let told = heard.clone();
        tabs.listen(move || *told.borrow_mut() += 1);
        tabs.view("p1", "board");
        assert_eq!(
            tabs.get().pending.get("p1").map(String::as_str),
            Some("board")
        );
        assert_eq!(saved.get(STORED), None);
        tabs.seed(ids(&["p1"]), &BTreeSet::from(["p1".to_owned()]));
        assert_eq!(
            tabs.kept().unwrap().rooms.get("p1").map(String::as_str),
            Some("board")
        );
        tabs.change(|kept| {
            arrived(
                kept,
                "p2",
                TabPlace::Thread {
                    thread_id: "t".into(),
                },
            )
        });
        tabs.view("p2", "talk");
        let kept = tabs.kept().unwrap();
        assert_eq!(kept.open, ids(&["p1", "p2"]));
        assert_eq!(kept.rooms.get("p2").map(String::as_str), Some("talk"));
        let before = *heard.borrow();
        tabs.view("p2", "talk");
        assert_eq!(
            *heard.borrow(),
            before,
            "the same view again changes nothing"
        );
        // Kept for the next launch.
        assert_eq!(Tabs::new(saved).kept(), Some(kept));
    }

    #[test]
    fn keeps_the_last_threads_read_and_their_projects() {
        let tabs = Tabs::new(Saved::in_memory());
        for n in 0..THREADS_KEPT + 5 {
            tabs.visit(&format!("t{n}"), "p1");
        }
        let state = tabs.get();
        assert_eq!(state.threads.len(), THREADS_KEPT);
        assert_eq!(state.project_of("t0"), None);
        assert_eq!(
            state.project_of(&format!("t{}", THREADS_KEPT + 4)),
            Some("p1")
        );
        tabs.visit("t5", "p2");
        assert_eq!(tabs.get().project_of("t5"), Some("p2"));
        assert_eq!(
            tabs.get().threads.last().map(|(t, _)| t.as_str()),
            Some("t5")
        );
    }
}
