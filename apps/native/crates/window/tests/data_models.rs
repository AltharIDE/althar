//! The models each agent offers, read once for the window and shared by every picker (`data/models.ts`; its tests are
//! tests/renderer/shared/models/models.test.tsx's `reading the models` and `naming a model on a screen`, and
//! tests/renderer/data/modelsBrowser.test.tsx): read once and again while an agent is still being asked; what the person
//! changes shows in the frame it is pressed, however long the runtime takes, and only a change that doesn't go through is
//! taken back.

mod models_fixtures;
mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{AgentModels, ApiError};
use althar_window::data::models::Models;
use althar_window::shared::models::catalog::{Keeping, catalog_of, default_effort_of};
use althar_window::shared::models::model_names::ModelNames;
use serde_json::{Value, json};

use models_fixtures::*;
use support::{Opened, opened};

/// What every agent's models are, as a line: `claude-code:3 codex:2 opencode:0`.
fn line(models: &Models) -> String {
    models.known().map_or("none yet".to_owned(), |known| {
        known
            .iter()
            .map(|agent| format!("{}:{}", agent.agent_id, agent.models.len()))
            .collect::<Vec<_>>()
            .join(" ")
    })
}

fn json_of(models: &[AgentModels]) -> Value {
    serde_json::to_value(models).unwrap()
}

#[test]
fn reads_them_once_for_the_window_and_again_shortly_while_an_agent_is_still_being_asked() {
    let opened = opened();
    let asked: Vec<AgentModels> = models()
        .into_iter()
        .map(|mut agent| {
            if agent.agent_id == "opencode" {
                agent.models = vec![serde_json::from_value(plain("m", "M")).unwrap()];
                agent.probing = false;
            }
            agent
        })
        .collect();
    let (first, then) = (json_of(&models()), json_of(&asked));
    let times = Rc::new(Cell::new(0));
    let counting = times.clone();
    opened.calls.answer("GetModels", move |_| {
        counting.set(counting.get() + 1);
        Ok(if counting.get() == 1 {
            first.clone()
        } else {
            then.clone()
        })
    });
    let models = Models::new(&opened.workspace);
    assert_eq!(line(&models), "none yet");
    let (one, two) = (models.watch(|| ()), models.watch(|| ()));
    opened.runtime.run();
    assert_eq!(line(&models), "claude-code:3 codex:2 opencode:0");
    assert_eq!(opened.calls.made_of("GetModels").len(), 1);
    opened.runtime.adjust(2000);
    assert_eq!(line(&models), "claude-code:3 codex:2 opencode:1");
    opened.runtime.adjust(4000);
    assert_eq!(opened.calls.made_of("GetModels").len(), 2);
    drop((one, two));
}

/// While an agent is asked for long, every picker that comes reads them, and none starts asking for itself: they are read
/// again once in a moment, and only a model come or gone is told.
#[test]
fn asks_again_once_in_a_moment_however_many_pickers_came_and_tells_only_what_changed() {
    let opened = opened();
    let still = models();
    assert!(still.iter().any(|agent| agent.probing));
    let still = json_of(&still);
    opened.calls.answer("GetModels", move |_| Ok(still.clone()));
    let shared = Models::new(&opened.workspace);
    let told = Rc::new(Cell::new(0));
    let mut pickers = Vec::new();
    for _ in 0..5 {
        let telling = told.clone();
        pickers.push(shared.watch(move || telling.set(telling.get() + 1)));
        opened.runtime.run();
    }
    assert_eq!(told.replace(0), 1, "the first, as they are first read");
    let before = opened.calls.made_of("GetModels").len();
    opened.runtime.adjust(20_000);
    assert_eq!(opened.calls.made_of("GetModels").len() - before, 10);
    assert_eq!(told.get(), 0);
    drop(pickers);
}

/// The models as the runtime has Codex's: the person's defaults, and the models they switched off.
fn codex_with(defaults: Value, blocked: Value) -> Value {
    let mut settled = models();
    for agent in &mut settled {
        agent.probing = false;
    }
    let mut value = json_of(&settled);
    value[1]["defaults"] = defaults;
    value[1]["blocked"] = blocked;
    value
}

fn codex_defaults(models: &Models) -> Value {
    let known = models.known().unwrap();
    serde_json::to_value(
        &known
            .iter()
            .find(|one| one.agent_id == "codex")
            .unwrap()
            .defaults,
    )
    .unwrap()
}

#[test]
fn reads_them_again_once_the_person_sets_a_default_effort_and_shows_the_runtimes_word_when_it_isnt_set()
 {
    let opened = opened();
    let kept = Rc::new(RefCell::new(json!([])));
    let now = {
        let kept = kept.clone();
        move || codex_with(kept.borrow().clone(), json!([]))
    };
    opened.calls.hold("GetModels");
    opened.calls.answer("GetModels", move |_| Ok(now()));
    let sets = Rc::new(Cell::new(0));
    {
        let (kept, sets) = (kept.clone(), sets.clone());
        opened.calls.answer("SetDefaultEffort", move |payload| {
            sets.set(sets.get() + 1);
            if sets.get() == 1 {
                *kept.borrow_mut() =
                    json!([{ "model": payload["model"], "effort": payload["effort"] }]);
                Ok(Value::Null)
            } else {
                Err(Failed::of(ApiError::request_failed("The port closed")))
            }
        });
    }
    let models = Models::new(&opened.workspace);
    let _watching = models.watch(|| ());
    // Set while the first read is on its way: read again once it is back.
    models.set_default_effort("codex", "gpt-5.2", "high", || ());
    opened.runtime.run();
    assert_eq!(
        opened
            .calls
            .made_of("SetDefaultEffort")
            .iter()
            .map(|made| (
                made["agentId"].clone(),
                made["model"].clone(),
                made["effort"].clone()
            ))
            .collect::<Vec<_>>(),
        [(json!("codex"), json!("gpt-5.2"), json!("high"))]
    );
    assert!(opened.calls.let_go("GetModels"));
    opened.runtime.run();
    assert_eq!(
        codex_defaults(&models),
        json!([{ "model": "gpt-5.2", "effort": "high" }])
    );
    assert!(opened.calls.let_go("GetModels"));
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("GetModels").len(), 2);
    // One that isn't set is taken back, to what the runtime has, read afresh.
    models.set_default_effort("codex", "gpt-5.2", "high", || ());
    opened.runtime.run();
    assert_eq!(sets.get(), 2);
    assert_eq!(opened.calls.made_of("GetModels").len(), 3);
    assert!(opened.calls.let_go("GetModels"));
    opened.runtime.run();
    assert_eq!(
        codex_defaults(&models),
        json!([{ "model": "gpt-5.2", "effort": "high" }])
    );
}

#[test]
fn reads_them_again_once_the_agents_sign_ins_are_checked_again_one_found_signed_in_may_only_now_say_them()
 {
    let opened = opened();
    let settled = codex_with(json!([]), json!([]));
    opened
        .calls
        .answer("GetModels", move |_| Ok(settled.clone()));
    let models = Models::new(&opened.workspace);
    let _watching = models.watch(|| ());
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("GetModels").len(), 1);
    // `recheckStatus` asks the agents again, and then the models: `read_again`.
    models.read_again();
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("GetModels").len(), 2);
}

#[test]
fn offers_each_agents_own_default_when_they_cant_be_read() {
    let opened = opened();
    opened.calls.answer("GetModels", |_| {
        Err(Failed::of(ApiError::request_failed("The port closed")))
    });
    let models = Models::new(&opened.workspace);
    let _watching = models.watch(|| ());
    opened.runtime.run();
    assert!(!opened.calls.made_of("GetModels").is_empty());
    assert_eq!(line(&models), "none yet");
}

#[test]
fn keeps_its_route_on_hover_before_and_after_the_agent_lists_it_and_under_an_account() {
    let opened = opened();
    let listed = Rc::new(RefCell::new(None::<Value>));
    {
        let listed = listed.clone();
        opened.calls.hold("GetModels");
        opened
            .calls
            .answer("GetModels", move |_| Ok(listed.borrow().clone().unwrap()));
    }
    let models = Models::new(&opened.workspace);
    let _watching = models.watch(|| ());
    opened.runtime.run();
    let named = |models: &Models, account: Option<&str>| {
        let known = models.known();
        let names = ModelNames::new(known.as_deref().map(Vec::as_slice), Some(&agents()));
        let info = names.model(
            Some("opencode"),
            Some("opencode-go/deepseek-v4.1-flash"),
            account,
        );
        format!("{}|{}", info.name, info.via.unwrap_or_default())
    };
    // Before OpenCode has reported its models: the id in people's words, the route on hover.
    assert_eq!(named(&models, None), "DeepSeek V4.1 Flash|via OpenCode Go");
    assert_eq!(
        named(&models, Some("work")),
        "DeepSeek V4.1 Flash|via OpenCode Go · work"
    );
    // Once it lists the model by its bare id, with a name that leaves the provider out, the stored id still gives the
    // route: the name stays and the hover keeps OpenCode Go.
    let mut all = models_fixtures::models();
    all[2] = opencode_models(vec![plain("deepseek-v4.1-flash", "DeepSeek V4.1 Flash")]);
    *listed.borrow_mut() = Some(json_of(&all));
    assert!(opened.calls.let_go("GetModels"));
    opened.runtime.run();
    assert_eq!(named(&models, None), "DeepSeek V4.1 Flash|via OpenCode Go");
    assert_eq!(
        named(&models, Some("work")),
        "DeepSeek V4.1 Flash|via OpenCode Go · work"
    );
}

// The full model picker's data: what is pressed shows at once.

/// A runtime whose every read after the first and every write answers only when the test says.
struct Slow {
    opened: Opened,
    answer: Rc<RefCell<Value>>,
    models: Models,
    shown: Rc<RefCell<Vec<String>>>,
    failed: Rc<Cell<u32>>,
    _watching: althar_window::data::models::Watching,
}

fn slow_runtime() -> Slow {
    let opened = opened();
    let answer = Rc::new(RefCell::new(codex_with(json!([]), json!([]))));
    {
        let answer = answer.clone();
        opened
            .calls
            .answer("GetModels", move |_| Ok(answer.borrow().clone()));
    }
    let models = Models::new(&opened.workspace);
    let shown = Rc::new(RefCell::new(Vec::new()));
    let watching = {
        let (watched, shown) = (models.clone(), shown.clone());
        models.watch(move || shown.borrow_mut().push(effort_shown(&watched)))
    };
    opened.runtime.run();
    for tag in ["GetModels", "SetDefaultEffort", "SetModelBlocked"] {
        opened.calls.hold(tag);
        opened.calls.accept(tag);
    }
    opened.calls.answer("GetModels", {
        let answer = answer.clone();
        move |_| Ok(answer.borrow().clone())
    });
    Slow {
        opened,
        answer,
        models,
        shown,
        failed: Rc::new(Cell::new(0)),
        _watching: watching,
    }
}

fn effort_shown(models: &Models) -> String {
    let known = models.known().unwrap();
    let catalog = catalog_of(
        &known,
        &signed_in_agents(),
        Keeping {
            with_blocked: true,
            ..Keeping::default()
        },
    );
    let info = catalog
        .models
        .iter()
        .find(|info| info.id == "codex:gpt-5.2")
        .unwrap()
        .clone();
    default_effort_of(&catalog, &info).unwrap_or_default()
}

fn signed_in_agents() -> Vec<althar_contract::AgentStatus> {
    agents()
        .into_iter()
        .filter(|agent| agent.sign_in != althar_contract::SignIn::SignedOut)
        .collect()
}

fn switched_off(models: &Models) -> bool {
    models.known().unwrap().iter().any(|agent| {
        agent.agent_id == "codex" && agent.blocked.iter().any(|model| model == "gpt-5.2")
    })
}

impl Slow {
    fn choose_effort(&self, effort: &str) {
        let failed = self.failed.clone();
        self.models
            .set_default_effort("codex", "gpt-5.2", effort, move || {
                failed.set(failed.get() + 1)
            });
    }

    fn switch_off(&self, blocked: bool) {
        let failed = self.failed.clone();
        self.models
            .set_model_blocked("codex", "gpt-5.2", blocked, move || {
                failed.set(failed.get() + 1)
            });
    }

    fn run(&self) {
        self.opened.runtime.run();
    }

    fn reads(&self) -> usize {
        self.opened.calls.held("GetModels")
    }

    fn let_read_land(&self, defaults: Value, blocked: Value) {
        *self.answer.borrow_mut() = codex_with(defaults, blocked);
        assert!(self.opened.calls.let_go("GetModels"));
        self.run();
    }

    fn effort_writes(&self) -> Vec<Value> {
        self.opened
            .calls
            .made_of("SetDefaultEffort")
            .into_iter()
            .map(|made| made["effort"].clone())
            .collect()
    }
}

#[test]
fn shows_a_default_effort_and_a_model_switched_off_as_they_are_pressed_while_the_runtime_hasnt_answered()
 {
    let slow = slow_runtime();
    assert_eq!(effort_shown(&slow.models), "Medium");
    slow.choose_effort("high");
    // In the same frame: nothing has answered, and no read has landed.
    assert_eq!(effort_shown(&slow.models), "High");
    slow.switch_off(true);
    assert!(switched_off(&slow.models));
    slow.run();
    let made = &slow.opened.calls.made_of("SetDefaultEffort")[0];
    assert_eq!(
        (
            made["agentId"].clone(),
            made["model"].clone(),
            made["effort"].clone()
        ),
        (json!("codex"), json!("gpt-5.2"), json!("high"))
    );
    let made = &slow.opened.calls.made_of("SetModelBlocked")[0];
    assert_eq!(
        (
            made["agentId"].clone(),
            made["model"].clone(),
            made["blocked"].clone()
        ),
        (json!("codex"), json!("gpt-5.2"), json!(true))
    );
    // Taken, then confirmed by a read that began after: the read says from there, and says the same.
    assert!(slow.opened.calls.let_go("SetDefaultEffort"));
    assert!(slow.opened.calls.let_go("SetModelBlocked"));
    slow.run();
    assert_eq!(slow.reads(), 1);
    slow.let_read_land(
        json!([{ "model": "gpt-5.2", "effort": "high" }]),
        json!(["gpt-5.2"]),
    );
    // Both writes asked for a read: the one begun after them, and the one asked for while it was on its way.
    assert_eq!(slow.opened.calls.made_of("GetModels").len(), 3);
    assert_eq!(effort_shown(&slow.models), "High");
    assert!(switched_off(&slow.models));
    assert_eq!(slow.failed.get(), 0);
}

#[test]
fn takes_back_a_change_the_runtime_doesnt_take_with_a_line_and_makes_it_again_on_try_again() {
    let slow = slow_runtime();
    slow.switch_off(true);
    assert!(switched_off(&slow.models));
    slow.run();
    assert!(slow.opened.calls.lose("SetModelBlocked"));
    slow.run();
    assert!(!switched_off(&slow.models));
    assert_eq!(slow.failed.get(), 1, "Couldn’t switch gpt-5.2 off");
    // Try again.
    slow.switch_off(true);
    assert!(switched_off(&slow.models));
    slow.run();
    assert_eq!(slow.opened.calls.made_of("SetModelBlocked").len(), 2);
    slow.choose_effort("extra-high");
    assert_eq!(effort_shown(&slow.models), "Extra high");
    slow.run();
    assert!(slow.opened.calls.lose("SetDefaultEffort"));
    slow.run();
    assert_eq!(effort_shown(&slow.models), "Medium");
    assert_eq!(
        slow.failed.get(),
        2,
        "Couldn’t set gpt-5.2’s default effort to Extra high"
    );
    // The switch made again is still shown: its write hasn't answered.
    assert!(switched_off(&slow.models));
}

#[test]
fn settles_on_the_last_of_changes_made_one_after_another_with_no_older_value_shown_on_the_way() {
    let slow = slow_runtime();
    slow.shown.borrow_mut().clear();
    slow.shown.borrow_mut().push(effort_shown(&slow.models));
    slow.choose_effort("high");
    slow.choose_effort("low");
    assert_eq!(effort_shown(&slow.models), "Low");
    slow.run();
    // One write at a time for a model: the first is on its way, the rest wait for it.
    assert_eq!(slow.effort_writes().len(), 1);
    // The first isn't taken: no line, nor anything taken back, as a later change speaks for the model now, and is written next.
    assert!(slow.opened.calls.lose("SetDefaultEffort"));
    slow.run();
    assert_eq!(slow.effort_writes(), [json!("high"), json!("low")]);
    assert_eq!(effort_shown(&slow.models), "Low");
    slow.choose_effort("extra-high");
    // A read begun before the runtime takes the last, which lands after it with an older value.
    slow.models.read_again();
    slow.run();
    assert!(slow.opened.calls.let_go("SetDefaultEffort"));
    slow.run();
    assert_eq!(
        slow.effort_writes(),
        [json!("high"), json!("low"), json!("extra-high")]
    );
    assert!(slow.opened.calls.let_go("SetDefaultEffort"));
    slow.run();
    slow.let_read_land(json!([{ "model": "gpt-5.2", "effort": "low" }]), json!([]));
    assert_eq!(slow.reads(), 1);
    assert_eq!(effort_shown(&slow.models), "Extra high");
    // The read begun after it confirms it, and from there the reads say.
    slow.let_read_land(
        json!([{ "model": "gpt-5.2", "effort": "extra-high" }]),
        json!([]),
    );
    assert_eq!(slow.opened.calls.made_of("GetModels").len(), 3);
    assert_eq!(effort_shown(&slow.models), "Extra high");
    slow.models.read_again();
    slow.run();
    assert_eq!(slow.reads(), 1);
    slow.let_read_land(json!([{ "model": "gpt-5.2", "effort": "high" }]), json!([]));
    assert_eq!(effort_shown(&slow.models), "High");
    // Until then, from the one there was, it showed each of the person's choices in turn, and never went back to an older one.
    let mut shown: Vec<String> = Vec::new();
    for effort in slow.shown.borrow().iter() {
        if shown.last() != Some(effort) {
            shown.push(effort.clone());
        }
    }
    assert_eq!(shown, ["Medium", "High", "Low", "Extra high", "High"]);
    assert_eq!(slow.failed.get(), 0);
}

#[test]
fn keeps_the_last_effort_the_runtime_took_when_a_later_one_isnt_never_a_read_from_before_it() {
    let slow = slow_runtime();
    slow.shown.borrow_mut().clear();
    slow.shown.borrow_mut().push(effort_shown(&slow.models));
    // Taken while a later change waited for it: the later one is written next, and isn't taken.
    slow.choose_effort("high");
    slow.choose_effort("low");
    slow.run();
    assert!(slow.opened.calls.let_go("SetDefaultEffort"));
    slow.run();
    assert_eq!(slow.effort_writes().len(), 2);
    assert!(slow.opened.calls.lose("SetDefaultEffort"));
    slow.run();
    assert_eq!(
        slow.failed.get(),
        1,
        "Couldn’t set gpt-5.2’s default effort to Low"
    );
    assert_eq!(effort_shown(&slow.models), "High");
    // The read from after it says High too; a read from before never showed.
    assert_eq!(slow.reads(), 1);
    slow.let_read_land(json!([{ "model": "gpt-5.2", "effort": "high" }]), json!([]));
    assert_eq!(slow.opened.calls.made_of("GetModels").len(), 2);
    assert_eq!(effort_shown(&slow.models), "High");
    // Taken, its read still out, then a later one made and not taken before that read lands.
    slow.choose_effort("extra-high");
    slow.run();
    assert!(slow.opened.calls.let_go("SetDefaultEffort"));
    slow.run();
    assert_eq!(slow.reads(), 1);
    slow.choose_effort("low");
    slow.run();
    assert!(slow.opened.calls.lose("SetDefaultEffort"));
    slow.run();
    assert_eq!(
        slow.failed.get(),
        2,
        "Couldn’t set gpt-5.2’s default effort to Low"
    );
    assert_eq!(effort_shown(&slow.models), "Extra high");
    slow.let_read_land(
        json!([{ "model": "gpt-5.2", "effort": "extra-high" }]),
        json!([]),
    );
    assert_eq!(slow.reads(), 1);
    assert_eq!(effort_shown(&slow.models), "Extra high");
    slow.let_read_land(
        json!([{ "model": "gpt-5.2", "effort": "extra-high" }]),
        json!([]),
    );
    assert_eq!(slow.opened.calls.made_of("GetModels").len(), 4);
    assert_eq!(effort_shown(&slow.models), "Extra high");
    // Medium, the value from before anything was taken, never came back.
    let mut shown: Vec<String> = Vec::new();
    for effort in slow.shown.borrow().iter() {
        if shown.last() != Some(effort) {
            shown.push(effort.clone());
        }
    }
    assert_eq!(
        shown,
        [
            "Medium",
            "High",
            "Low",
            "High",
            "Extra high",
            "Low",
            "Extra high"
        ]
    );
}
