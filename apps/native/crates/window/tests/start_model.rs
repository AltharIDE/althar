//! The start screen's view model (the renderer's `features/start/useStart.ts`, as `start.test.tsx` tests it through the
//! screens): the agents' accounts changed, each shown at once and kept over an older read, and an agent downloaded.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{ApiError, SignIn};
use althar_window::features::start::model::{MoveTo, StartModel};
use serde_json::{Value, json};

use support::{Opened, opened};

fn account(id: &str, name: &str) -> Value {
    json!({
        "adoptedFrom": null, "home": null, "id": id, "name": name, "outUntil": null, "paidBy": "plan",
        "signIn": "signed_in",
    })
}

fn agent(id: &str, accounts: Vec<Value>) -> Value {
    json!({
        "accounts": accounts, "addsAccounts": true, "download": null, "guide": null, "id": id, "installed": true,
        "kept": true, "login": "codex login", "name": id, "problem": null, "signIn": "signed_in", "version": null,
        "ways": [],
    })
}

/// The model over one agent whose accounts the runtime has as `kept` says.
fn started() -> (Opened, Rc<StartModel>, Rc<RefCell<Vec<Value>>>) {
    let opened = opened();
    let kept = Rc::new(RefCell::new(vec![
        account("acc_usual", "main"),
        account("acc_work", "work"),
    ]));
    let has = kept.clone();
    opened.calls.answer("Status", move |_| {
        Ok(json!({
            "agents": [agent("codex", has.borrow().clone())], "apiVersion": 1, "appVersion": "0.0.0",
        }))
    });
    opened.calls.answer("ListProjects", |_| {
        Ok(json!({ "cursor": 0, "projects": [] }))
    });
    let model = StartModel::new(opened.workspace.clone(), &opened.scope, true, false);
    opened.runtime.run();
    (opened, model, kept)
}

fn names(model: &StartModel) -> Vec<String> {
    let agent = model.agent("codex").unwrap();
    agent.accounts.into_iter().map(|one| one.name).collect()
}

#[test]
fn renames_moves_and_removes_accounts_each_shown_at_once() {
    let (opened, model, kept) = started();
    for tag in ["RenameAccount", "OrderAccounts", "RemoveAccount"] {
        opened.calls.accept(tag);
    }
    model.rename_account("acc_work", "work plan");
    assert_eq!(names(&model), ["main", "work plan"], "before it is sent");
    kept.borrow_mut()[1] = account("acc_work", "work plan");
    opened.runtime.run();
    model.move_account("codex", "acc_work", MoveTo::Up);
    assert_eq!(names(&model), ["work plan", "main"]);
    kept.borrow_mut().swap(0, 1);
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("OrderAccounts")[0]["accountIds"],
        json!(["acc_work", "acc_usual"])
    );
    model.remove_account("acc_work");
    assert_eq!(names(&model), ["main"]);
    kept.borrow_mut().remove(0);
    opened.runtime.run();
    assert_eq!(names(&model), ["main"]);
    assert_eq!(model.error(), None);
}

#[test]
fn an_older_read_never_takes_a_change_back() {
    let (opened, model, kept) = started();
    opened.calls.accept("RenameAccount");
    opened.calls.hold("RenameAccount");
    model.rename_account("acc_work", "work plan");
    model.recheck();
    opened.runtime.run();
    assert_eq!(
        names(&model),
        ["main", "work plan"],
        "read before its answer"
    );
    kept.borrow_mut()[1] = account("acc_work", "work plan");
    opened.calls.let_go("RenameAccount");
    opened.runtime.run();
    assert_eq!(names(&model), ["main", "work plan"]);
    // From here it is the runtime's to say.
    kept.borrow_mut()[1] = account("acc_work", "elsewhere");
    model.recheck();
    opened.runtime.run();
    assert_eq!(names(&model), ["main", "elsewhere"]);
}

#[test]
fn a_change_refused_comes_back_and_says_why() {
    let (opened, model, _) = started();
    opened.calls.answer("RenameAccount", |_| {
        Err(Failed::of(ApiError::new("Refused", "Not that name.")))
    });
    model.rename_account("acc_work", "x");
    opened.runtime.run();
    assert_eq!(names(&model), ["main", "work"]);
    assert_eq!(model.error().as_deref(), Some("Not that name."));
    assert_eq!(model.name_unsent("acc_work").as_deref(), Some("x"));
    assert_eq!(model.name_unsent("acc_main"), None);
}

#[test]
fn offers_to_remove_an_account_anyway_when_its_sign_out_didnt_work() {
    let (opened, model, kept) = started();
    opened.calls.answer("RemoveAccount", |asked| {
        if asked["anyway"] == json!(true) {
            return Ok(Value::Null);
        }
        Err(Failed::of(ApiError::new(
            "SignOutFailed",
            "Its sign-in may stay on this computer.",
        )))
    });
    model.remove_account("acc_work");
    opened.runtime.run();
    assert_eq!(names(&model), ["main", "work"], "it stays");
    assert_eq!(model.unremoved().as_deref(), Some("acc_work"));
    model.remove_anyway();
    kept.borrow_mut().remove(1);
    opened.runtime.run();
    assert_eq!(model.unremoved(), None);
    assert_eq!(names(&model), ["main"]);
}

#[test]
fn an_account_signed_out_shows_so_at_once_with_its_agent() {
    let (opened, model, _) = started();
    opened.calls.accept("SignOutAccount");
    model.sign_out_account("acc_usual");
    assert_eq!(model.agent("codex").unwrap().sign_in, SignIn::SignedIn);
    model.sign_out_account("acc_work");
    let agent = model.agent("codex").unwrap();
    assert_eq!(agent.sign_in, SignIn::SignedOut);
    assert!(
        agent
            .accounts
            .iter()
            .all(|one| one.sign_in == SignIn::SignedOut)
    );
    opened.runtime.run();
}

#[test]
fn says_why_an_agents_download_didnt_finish() {
    let (opened, model, _) = started();
    opened.calls.answer("InstallAgent", |_| {
        Err(Failed::of(ApiError::new(
            "InstallFailed",
            "GitHub couldn’t be reached to find OpenCode.",
        )))
    });
    model.install("opencode");
    opened.runtime.run();
    assert_eq!(
        model.install_failed("opencode").as_deref(),
        Some("GitHub couldn’t be reached to find OpenCode.")
    );
    assert_eq!(
        opened
            .calls
            .made_of("Status")
            .last()
            .unwrap()
            .get("recheck"),
        Some(&json!(true)),
        "each agent asked again after"
    );
}

#[test]
fn an_agent_shows_it_downloads_from_the_press_whatever_a_read_sent_with_it_says() {
    let opened = opened();
    opened.calls.answer("Status", |_| {
        let mut away = agent("opencode", Vec::new());
        away["installed"] = json!(false);
        away["download"] = json!({ "installing": false, "pinned": null, "size": "45 MB" });
        Ok(json!({ "agents": [away], "apiVersion": 1, "appVersion": "0.0.0" }))
    });
    opened.calls.answer("ListProjects", |_| {
        Ok(json!({ "cursor": 0, "projects": [] }))
    });
    opened.calls.accept("InstallAgent");
    let model = StartModel::new(opened.workspace.clone(), &opened.scope, true, false);
    opened.runtime.run();
    let downloading = || {
        model
            .agent("opencode")
            .unwrap()
            .download
            .unwrap()
            .installing
    };
    assert!(!downloading());
    model.install("opencode");
    assert!(downloading());
    opened.runtime.run();
    assert!(!downloading(), "answered, it stands as the runtime says");
}
