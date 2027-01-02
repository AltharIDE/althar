//! The pages beside the conversations, as this window shows them (ADR-100; the renderer's `features/browser/pages.ts`):
//! where each owner's page is, beside its conversation or in a tab of its own, and which conversation it came from, for
//! its tab to go back to. The page itself is the app's, and outlives where it shows. Where each shows is kept, so Althar
//! started again shows each page the app still has where it was; the others are forgotten.

use std::cell::RefCell;
use std::rc::Rc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::state::Saved;

/// Where an owner's page shows: beside its conversation, or in a tab of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Where {
    Beside,
    Tab,
}

/// The conversation a page came from, for its tab to go back beside, and the draft its comments go to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Origin {
    Task { thread_id: String, draft: String },
    Project { project_id: String, draft: String },
}

const STORED: &str = "althar.pages";

#[derive(Clone, Debug, Default)]
struct Held {
    /// In order: a tab goes after the others.
    placed: Vec<(String, Where)>,
    origins: Vec<(String, Origin)>,
}

/// What the window kept, as much of it as reads as it should.
fn stored_from(raw: Option<Value>) -> Held {
    let Some(raw) = raw else {
        return Held::default();
    };
    let placed = raw["placed"].as_array().into_iter().flatten();
    let origins = raw["origins"].as_object().into_iter().flatten();
    Held {
        placed: placed
            .filter_map(|one| serde_json::from_value(one.clone()).ok())
            .collect(),
        origins: origins
            .filter_map(|(owner, one)| {
                Some((owner.clone(), serde_json::from_value(one.clone()).ok()?))
            })
            .collect(),
    }
}

type Hears = Rc<dyn Fn()>;

struct Inner {
    saved: Saved,
    held: RefCell<Held>,
    listeners: RefCell<Vec<Hears>>,
}

/// Where the window's pages show. Clones are the same.
#[derive(Clone)]
pub struct Pages(Rc<Inner>);

impl Pages {
    /// The one over what the window keeps.
    pub fn of(saved: &Saved) -> Pages {
        saved.once(|| {
            Pages(Rc::new(Inner {
                held: RefCell::new(stored_from(saved.get_json(STORED))),
                listeners: RefCell::default(),
                saved: saved.clone(),
            }))
        })
    }

    /// Hears each change of where a page shows, as long as the window is.
    pub fn listen(&self, hears: impl Fn() + 'static) {
        self.0.listeners.borrow_mut().push(Rc::new(hears));
    }

    fn changed(&self) {
        let held = self.0.held.borrow().clone();
        if held.placed.is_empty() {
            self.0.saved.remove(STORED);
        } else {
            let origins: Map<String, Value> = held
                .origins
                .iter()
                .filter(|(owner, _)| held.placed.iter().any(|(one, _)| one == owner))
                .map(|(owner, origin)| (owner.clone(), json!(origin)))
                .collect();
            self.0.saved.set_json(
                STORED,
                &json!({ "placed": held.placed, "origins": origins }),
            );
        }
        let listeners = self.0.listeners.borrow().clone();
        for hears in listeners {
            hears();
        }
    }

    pub fn place_of(&self, owner: &str) -> Option<Where> {
        let held = self.0.held.borrow();
        let found = held.placed.iter().find(|(one, _)| one == owner);
        found.map(|(_, at)| *at)
    }

    pub fn origin_of(&self, owner: &str) -> Option<Origin> {
        let held = self.0.held.borrow();
        let found = held.origins.iter().find(|(one, _)| one == owner);
        found.map(|(_, origin)| origin.clone())
    }

    /// Shows an owner's page beside its conversation, or in its tab, remembering the conversation it came from. A tab goes
    /// after the others: placed again, it moves to the end.
    pub fn place(&self, owner: &str, at: Where, origin: Option<Origin>) {
        let was = self.place_of(owner);
        {
            let mut held = self.0.held.borrow_mut();
            if let Some(origin) = origin {
                held.origins.retain(|(one, _)| one != owner);
                held.origins.push((owner.to_owned(), origin));
            }
            if was != Some(at) {
                held.placed.retain(|(one, _)| one != owner);
                held.placed.push((owner.to_owned(), at));
            }
        }
        self.changed();
    }

    /// Takes the page from where it shows; the app still has it, to show again.
    pub fn hide(&self, owner: &str) {
        self.forget(owner);
    }

    /// Forgets an owner's page, once it is closed; where it came from stays, for its tab to go back to.
    pub fn forget(&self, owner: &str) {
        let known = self.place_of(owner).is_some();
        self.0
            .held
            .borrow_mut()
            .placed
            .retain(|(one, _)| one != owner);
        if known {
            self.changed();
        }
    }

    /// Forgets every page the app no longer has, as Althar starts: closed with their tasks, or as it quit.
    pub fn keep_only(&self, has: impl Fn(&str) -> bool) {
        let gone: Vec<String> = {
            let held = self.0.held.borrow();
            let gone = held.placed.iter().filter(|(owner, _)| !has(owner));
            gone.map(|(owner, _)| owner.clone()).collect()
        };
        for owner in gone {
            self.forget(&owner);
        }
    }

    /// The tabs' pages, in the order they were opened as tabs.
    pub fn tabs(&self) -> Vec<String> {
        let held = self.0.held.borrow();
        let tabs = held.placed.iter().filter(|(_, at)| *at == Where::Tab);
        tabs.map(|(owner, _)| owner.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn task(thread: &str) -> Origin {
        Origin::Task {
            thread_id: thread.into(),
            draft: format!("thread:{thread}"),
        }
    }

    #[test]
    fn a_page_goes_to_a_tab_after_the_others_and_back_remembering_where_it_came_from() {
        let saved = Saved::in_memory();
        let pages = Pages::of(&saved);
        let heard = Rc::new(Cell::new(0));
        let hearing = heard.clone();
        pages.listen(move || hearing.set(hearing.get() + 1));
        pages.place("task_1", Where::Beside, Some(task("t1")));
        pages.place("task_2", Where::Tab, Some(task("t2")));
        pages.place("task_1", Where::Tab, None);
        assert_eq!(pages.tabs(), ["task_2", "task_1"]);
        assert_eq!(pages.origin_of("task_1"), Some(task("t1")));
        pages.place("task_2", Where::Beside, None);
        assert_eq!(pages.tabs(), ["task_1"]);
        pages.forget("task_1");
        assert_eq!(pages.place_of("task_1"), None);
        assert_eq!(
            pages.origin_of("task_1"),
            Some(task("t1")),
            "its tab goes back"
        );
        assert_eq!(heard.get(), 5);
    }

    #[test]
    fn started_again_it_has_them_where_they_were_as_the_renderer_kept_them_and_forgets_those_gone()
    {
        let saved = Saved::in_memory();
        saved.set(
            STORED,
            r#"{"placed":[["task_1","tab"],["proj_1","beside"],["bad","nowhere"]],"origins":{
                "task_1":{"kind":"task","threadId":"t1","draft":"thread:t1"},
                "proj_1":{"kind":"project","projectId":"proj_1","draft":"coordinator:proj_1"},"bad":{"kind":"no"}}}"#,
        );
        let pages = Pages::of(&saved);
        assert_eq!(pages.tabs(), ["task_1"]);
        assert_eq!(pages.place_of("proj_1"), Some(Where::Beside));
        assert_eq!(pages.place_of("bad"), None);
        assert_eq!(pages.origin_of("task_1"), Some(task("t1")));
        pages.keep_only(|owner| owner == "proj_1");
        let kept: Value = saved.get_json(STORED).expect("kept");
        assert_eq!(
            kept,
            json!({
                "placed": [["proj_1", "beside"]],
                "origins": { "proj_1": { "kind": "project", "projectId": "proj_1", "draft": "coordinator:proj_1" } },
            })
        );
        pages.forget("proj_1");
        assert_eq!(saved.get(STORED), None);
    }

    #[test]
    fn nothing_kept_or_not_as_it_should_be_is_no_page() {
        for raw in ["null", "[]", r#"{"placed":3}"#] {
            let saved = Saved::in_memory();
            saved.set(STORED, raw);
            assert!(Pages::of(&saved).tabs().is_empty());
        }
    }
}
