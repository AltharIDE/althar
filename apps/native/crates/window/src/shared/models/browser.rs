//! Every model the agents offer, over the window (the renderer's `ModelsBrowser`): searched, pinned, switched off or on
//! again, each with the effort it starts at. A change that didn't go through is said in its foot until the next one.

use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::{AgentModels, AgentStatus};
use althar_kit_composer::model_browser::{
    Failed, ModelBrowser, ModelBrowserProps, ModelBrowserWords, RuntimeInfo as KitRuntime,
};
use althar_kit_composer::model_pick::ModelPick;
use althar_words::words;
use gpui_kit::{App, ElementId, SharedString, Window};

use super::catalog::{
    Catalog, Keeping, ModelPrefs, catalog_of, default_effort_of, default_pins, effort_id,
    toggle_pin, without_model,
};
use super::choice::{Choice, choice_of, key_of};
use super::view::{OnChoice, choice_picked, current_key};
use crate::data::models::Models;
use crate::model::{Scope, State};
use crate::shared::thread::kit;
use crate::state::Saved;

/// A change of the browser's: a model's default effort, by its key and the effort's name, or whether it is switched off.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    Effort(String, String),
    Off(String, bool),
}

/// What one opening of the browser lists.
pub struct Browse<'a> {
    pub agents: &'a [AgentStatus],
    /// A model it doesn't list, by key: for a step handed on, the one that failed it.
    pub without: Option<&'a str>,
    /// The model in use, by key.
    pub value: &'a str,
}

/// The browser of a window's models. Clones are the same.
#[derive(Clone)]
pub struct ModelsBrowser {
    models: Models,
    saved: Saved,
    failed: State<Option<(String, Change)>>,
}

impl ModelsBrowser {
    pub fn new(workspace: &Rc<Workspace>, saved: &Saved, scope: &Scope) -> ModelsBrowser {
        ModelsBrowser {
            models: Models::of(workspace),
            saved: saved.clone(),
            failed: State::new(None, scope),
        }
    }

    /// Makes an effort a model's default, by its key and the effort's name: an agent's own default has none to keep.
    pub fn make_default(&self, key: &str, effort: &str) {
        self.models_effort(key, effort, || {});
    }

    fn models_effort(&self, key: &str, effort: &str, failed: impl Fn() + 'static) {
        if let (agent, Some(model)) = choice_of(key) {
            let known = self.models.known().unwrap_or_default();
            let effort = effort_id(&catalog_of(&known, &[], every()), key, effort);
            self.models
                .set_default_effort(&agent, &model, &effort, failed);
        }
    }

    /// Makes a change, every picker showing it at once; taken back, with a line, if it isn't kept.
    fn change(&self, change: Change, name: &str) {
        self.failed.update(|failed| *failed = None);
        let text = &words().app.conversation.model_choice;
        let (key, said) = match &change {
            Change::Effort(key, effort) => (key, text.not_kept(name, effort)),
            Change::Off(key, off) => (key, text.not_switched(name, *off)),
        };
        // An agent's own default, whose model isn't known, has nothing to keep.
        let (agent, Some(model)) = choice_of(key) else {
            return;
        };
        let (kept, again) = (self.failed.clone(), change.clone());
        let failed = move || kept.update(|failed| *failed = Some((said.clone(), again.clone())));
        match &change {
            Change::Effort(key, effort) => self.models_effort(key, effort, failed),
            Change::Off(_, off) => self.models.set_model_blocked(&agent, &model, *off, failed),
        }
    }

    /// The browser as it stands: `on_pick` with the model's key, `on_close` as it closes with none.
    pub fn view(
        &self,
        id: impl Into<ElementId>,
        browse: &Browse<'_>,
        on_pick: impl Fn(&str, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ModelBrowser {
        let known = self.models.known().unwrap_or_default();
        let listed = |keeping: Keeping| -> Catalog {
            without_model(&catalog_of(&known, browse.agents, keeping), browse.without)
        };
        let catalog = listed(Keeping {
            apart: true,
            ..Keeping::default()
        });
        let every = Rc::new(listed(every()));
        let blocked: Vec<String> = known
            .iter()
            .flat_map(|offered| {
                offered
                    .blocked
                    .iter()
                    .map(|model| key_of(&offered.agent_id, Some(model)))
            })
            .collect();
        let pins = ModelPrefs::read(&self.saved)
            .pins
            .unwrap_or_else(|| default_pins(&catalog));
        let failed = self.failed.read(Clone::clone);
        let props = ModelBrowserProps {
            models: every.models.iter().map(kit::model).collect(),
            runtimes: every
                .runtimes
                .iter()
                .map(|runtime| KitRuntime {
                    id: runtime.id.clone().into(),
                    name: runtime.name.clone().into(),
                    how: runtime.how.clone().map(Into::into),
                    brand: runtime
                        .brand
                        .and_then(|mark| kit::brand(&format!("{mark:?}"))),
                })
                .collect(),
            value: browse.value.to_owned().into(),
            pins: shared(&pins),
            blocked: shared(&blocked),
            failed: failed.as_ref().map(|(text, _)| Failed {
                text: text.clone().into(),
            }),
            text: ModelBrowserWords {
                runtime_column: Some(words().app.conversation.model_choice.columns.runtime.into()),
                ..ModelBrowserWords::default()
            },
        };
        let name_of = {
            let every = every.clone();
            move |key: &str| {
                let info = every.models.iter().find(|info| info.id == key);
                info.map(|info| info.name.clone())
                    .or_else(|| choice_of(key).1)
                    .unwrap_or_else(|| key.to_owned())
            }
        };
        let (efforts, switches, retries) = (self.clone(), self.clone(), self.clone());
        let (effort_name, switch_name, retry_name) = (name_of.clone(), name_of.clone(), name_of);
        let saved = self.saved.clone();
        ModelBrowser::new(id, props)
            .default_effort(move |info| {
                let info = every.models.iter().find(|one| one.id == info.id.as_ref())?;
                default_effort_of(&catalog, info).map(Into::into)
            })
            .on_pick(move |key, window, cx| on_pick(&key, window, cx))
            .on_close(on_close)
            .on_toggle_pin(move |key, window, _| {
                toggle_pin(&saved, &key, &pins);
                // What is saved is no entity: only the whole window is sure to read it again.
                window.refresh_whole();
            })
            .on_toggle_blocked(move |key, _, _| {
                let off = !blocked.contains(&key.to_string());
                switches.change(Change::Off(key.to_string(), off), &switch_name(&key));
            })
            .on_set_default_effort(move |key, effort, _, _| {
                let change = Change::Effort(key.to_string(), effort.to_string());
                efforts.change(change, &effort_name(&key));
            })
            .on_retry(move |_, _| {
                if let Some((_, change)) = failed.clone() {
                    let (Change::Effort(key, _) | Change::Off(key, _)) = &change;
                    let name = retry_name(key);
                    retries.change(change, &name);
                }
            })
    }
}

/// What a picker's browser was opened on.
#[derive(Clone)]
struct Opened {
    known: Rc<Vec<AgentModels>>,
    agents: Rc<Vec<AgentStatus>>,
    value: Choice,
    on_change: OnChoice,
}

/// The browser behind a screen's pickers, one open at a time: each offers every model and to make its effort the model's
/// default, and the screen draws what is open ([`Browsing::over`]). Clones are the same.
#[derive(Clone)]
pub struct Browsing {
    browser: ModelsBrowser,
    open: State<Option<Opened>>,
}

impl Browsing {
    pub fn new(workspace: &Rc<Workspace>, saved: &Saved, scope: &Scope) -> Browsing {
        Browsing {
            browser: ModelsBrowser::new(workspace, saved, scope),
            open: State::new(None, scope),
        }
    }

    /// `picker`, of `value`, with every model behind it.
    pub fn offer(
        &self,
        picker: ModelPick,
        known: &[AgentModels],
        agents: &[AgentStatus],
        value: &Choice,
        on_change: OnChoice,
    ) -> ModelPick {
        let opened = Opened {
            known: Rc::new(known.to_vec()),
            agents: Rc::new(agents.to_vec()),
            value: value.clone(),
            on_change,
        };
        let open = self.open.clone();
        let picker = picker.on_browse(move |_, _| open.set(Some(opened.clone())));
        // An agent's own default, whose model isn't known, has no effort of its own to keep.
        let key = current_key(known, agents, value);
        if choice_of(&key).1.is_none() {
            return picker;
        }
        let browser = self.browser.clone();
        picker.on_make_default(move |effort, _, _| browser.make_default(&key, &effort))
    }

    /// Whether one is open ([`Browsing::over`]).
    pub fn is_open(&self) -> bool {
        self.open.read(Option::is_some)
    }

    /// The browser, while one is open, over the screen.
    pub fn over(&self, id: impl Into<ElementId>) -> Option<ModelBrowser> {
        let opened = self.open.cloned()?;
        let key = current_key(&opened.known, &opened.agents, &opened.value);
        let browse = Browse {
            agents: &opened.agents.clone(),
            without: None,
            value: &key,
        };
        let (picks, closes) = (self.open.clone(), self.open.clone());
        Some(self.browser.view(
            id,
            &browse,
            move |key, window, cx| {
                let next = choice_picked(&opened.known, &opened.agents, &opened.value, key);
                picks.set(None);
                (opened.on_change)(next, window, cx);
            },
            move |_, _| closes.set(None),
        ))
    }
}

/// The browser's own list: the models switched off too, to switch on again.
fn every() -> Keeping {
    Keeping {
        with_blocked: true,
        apart: true,
        ..Keeping::default()
    }
}

fn shared(keys: &[String]) -> Vec<SharedString> {
    keys.iter().cloned().map(Into::into).collect()
}
