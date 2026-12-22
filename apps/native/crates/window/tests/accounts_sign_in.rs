//! Signing an agent's account in (the renderer's `features/accounts/useAccountSignIn.ts`, as `start.test.tsx` tests it
//! through Settings' accounts).

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::ApiError;
use althar_window::features::accounts::sign_in::{AccountSignIn, Step, Way};
use althar_window::features::start::model::StartModel;
use althar_window::host::FakeHost;
use serde_json::{Value, json};

use support::{Opened, opened};

fn account(id: &str, name: &str, sign_in: &str) -> Value {
    json!({
        "adoptedFrom": null, "home": null, "id": id, "name": name, "outUntil": null, "paidBy": "plan",
        "signIn": sign_in,
    })
}

struct Signing {
    opened: Opened,
    start: Rc<StartModel>,
    model: Rc<AccountSignIn>,
    /// Codex's accounts, as the runtime has them.
    kept: Rc<RefCell<Vec<Value>>>,
}

/// Codex, signed in by the ways given, with these accounts; what each call answers by default.
fn signing(ways: Value, accounts: Vec<Value>) -> Signing {
    let opened = opened();
    let kept = Rc::new(RefCell::new(accounts));
    let has = kept.clone();
    let calls = &opened.calls;
    calls.answer("Status", move |_| {
        Ok(json!({
            "agents": [{
                "accounts": has.borrow().clone(), "addsAccounts": true, "download": null, "guide": null, "id": "codex",
                "installed": true, "kept": true, "login": "codex login", "name": "Codex", "problem": null,
                "signIn": "signed_in", "version": null, "ways": ways,
            }],
            "apiVersion": 1, "appVersion": "0.0.0",
        }))
    });
    calls.answer("ListProjects", |_| {
        Ok(json!({ "cursor": 0, "projects": [] }))
    });
    calls.answer("FindAccounts", |_| {
        Ok(json!({ "found": [{
            "grant": "grant_work", "name": "work", "path": "/Users/me/.codex-work", "tool": "codex-profiles",
        }] }))
    });
    calls.answer("AddAccount", |asked| {
        Ok(account(
            "acc_added",
            asked["name"].as_str().unwrap(),
            "signed_out",
        ))
    });
    calls.answer("SignInAccount", |_| {
        Ok(json!({ "line": "codex login", "opened": true }))
    });
    calls.answer("StartAccountSignIn", |_| {
        Ok(json!({ "flowId": "flow_account", "state": { "state": "starting" } }))
    });
    calls.answer("GetAccountSignIn", |_| Ok(json!({ "state": "starting" })));
    for tag in [
        "RemoveAccount",
        "RenameAccount",
        "CancelAccountSignIn",
        "PasteAccountSignInCode",
    ] {
        calls.accept(tag);
    }
    let start = StartModel::new(opened.workspace.clone(), &opened.scope, true, false);
    let host = Rc::new(FakeHost {
        picks: Some("grant_chosen".into()),
        ..FakeHost::default()
    });
    let model = AccountSignIn::new(start.clone(), host, &opened.scope);
    opened.runtime.run();
    Signing {
        opened,
        start,
        model,
        kept,
    }
}

impl Signing {
    /// Runs what is under way, and has the screen look at the agents, as it draws.
    fn run(&self) {
        self.opened.runtime.run();
        self.model.look();
    }

    fn step(&self) -> Option<Step> {
        self.model.signing_in().map(|flow| flow.step)
    }

    /// The ids of what `tag` was asked, by `key`.
    fn asked(&self, tag: &str, key: &str) -> Vec<String> {
        self.opened
            .calls
            .made_of(tag)
            .iter()
            .map(|asked| asked[key].as_str().unwrap_or_default().to_owned())
            .collect()
    }
}

fn usual() -> Value {
    account("acc_usual", "main", "signed_in")
}

#[test]
fn signs_a_new_account_in_in_terminal_says_when_it_isnt_yet_and_names_it_once_it_is() {
    let one = signing(
        json!([]),
        vec![usual(), account("acc_work", "work", "signed_in")],
    );
    one.model.add("codex");
    one.model.way(Way::Terminal);
    assert!(
        matches!(one.step(), Some(Step::Terminal { opened: true, .. })),
        "at once"
    );
    one.run();
    assert_eq!(one.asked("AddAccount", "name"), ["Account 3"]);
    assert_eq!(one.asked("SignInAccount", "accountId"), ["acc_added"]);
    // Back from Terminal, not signed in yet.
    one.kept
        .borrow_mut()
        .push(account("acc_added", "Account 3", "signed_out"));
    one.start.recheck();
    one.run();
    assert!(matches!(
        one.step(),
        Some(Step::Terminal {
            not_yet: true,
            unclear: false,
            ..
        })
    ));
    // Signed in now: named in its line.
    one.kept.borrow_mut()[2] = account("acc_added", "Account 3", "signed_in");
    one.model.check();
    assert!(matches!(
        one.step(),
        Some(Step::Terminal { checking: true, .. })
    ));
    one.run();
    assert_eq!(
        one.step(),
        Some(Step::Named {
            name: "Account 3".into(),
            who: None,
            paid: Some("on a plan".into()),
            saving: false,
        })
    );
    one.model.done("weekend");
    one.run();
    assert_eq!(one.asked("RenameAccount", "name"), ["weekend"]);
    assert_eq!(one.step(), None);
    assert!(one.asked("RemoveAccount", "accountId").is_empty());
}

#[test]
fn a_new_account_the_agent_cant_tell_is_signed_in_says_so() {
    let one = signing(json!([]), vec![usual()]);
    one.opened.calls.answer("AddAccount", |_| {
        Ok(account("acc_added", "Account 2", "unknown"))
    });
    one.model.add("codex");
    one.model.way(Way::Terminal);
    one.run();
    assert_eq!(one.asked("SignInAccount", "accountId"), ["acc_added"]);
    one.kept
        .borrow_mut()
        .push(account("acc_added", "Account 2", "unknown"));
    one.start.recheck();
    one.run();
    assert!(matches!(
        one.step(),
        Some(Step::Terminal { unclear: true, .. })
    ));
}

#[test]
fn signs_a_new_account_in_in_the_browser_takes_a_code_and_names_it_as_who_signed_in() {
    let one = signing(json!(["browser", "device"]), vec![usual()]);
    let stands = |refused: Value| json!({ "state": "browser", "link": "https://auth.openai.com/x", "paste": true, "refused": refused });
    let first = stands(Value::Null);
    one.opened
        .calls
        .answer("GetAccountSignIn", move |_| Ok(first.clone()));
    one.model.add("codex");
    one.model.way(Way::Browser);
    let host = "chatgpt.com".to_owned();
    assert_eq!(
        one.step(),
        Some(Step::Browser {
            host: host.clone(),
            link: None,
            paste: false,
            paste_error: None,
        }),
        "at once"
    );
    one.run();
    assert_eq!(one.asked("StartAccountSignIn", "way"), ["browser"]);
    one.model.paste("AB12");
    one.run();
    assert_eq!(one.asked("PasteAccountSignInCode", "code"), ["AB12"]);
    let second = stands(json!("Invalid code."));
    one.opened
        .calls
        .answer("GetAccountSignIn", move |_| Ok(second.clone()));
    one.opened.runtime.adjust(1_000);
    assert_eq!(
        one.step(),
        Some(Step::Browser {
            host,
            link: Some("https://auth.openai.com/x".into()),
            paste: true,
            paste_error: Some("Invalid code.".into()),
        })
    );
    one.opened.calls.answer("GetAccountSignIn", |_| {
        Ok(json!({ "state": "done", "who": "dana@northwind.io", "plan": "ChatGPT Team" }))
    });
    one.opened.runtime.adjust(1_000);
    assert_eq!(
        one.step(),
        Some(Step::Named {
            name: "Account 2".into(),
            who: Some("dana@northwind.io".into()),
            paid: Some("ChatGPT Team".into()),
            saving: false,
        })
    );
    // Done, it is asked no more.
    let asked = one.opened.calls.made_of("GetAccountSignIn").len();
    one.opened.runtime.adjust(5_000);
    assert_eq!(one.opened.calls.made_of("GetAccountSignIn").len(), asked);
    // Its own name kept: nothing to rename.
    one.model.done("Account 2");
    one.run();
    assert!(one.asked("RenameAccount", "name").is_empty());
    assert_eq!(one.step(), None);
}

#[test]
fn gives_a_one_time_code_signs_one_in_again_and_leaves_the_login_when_left() {
    let one = signing(
        json!(["browser", "device"]),
        vec![usual(), account("acc_x", "x", "signed_out")],
    );
    one.opened.calls.answer("GetAccountSignIn", |_| {
        Ok(json!({
            "state": "device", "code": "LNBY-V0Q5J", "page": "https://auth.openai.com/codex/device",
            "expiresAt": (jiff::Timestamp::now() + jiff::SignedDuration::from_mins(14)).to_string(),
        }))
    });
    one.model.again("codex", "acc_x");
    assert!(matches!(one.step(), Some(Step::Choose { .. })));
    one.model.way(Way::Code);
    one.run();
    assert_eq!(one.asked("StartAccountSignIn", "accountId"), ["acc_x"]);
    let shown = |opened| Step::Code {
        code: "LNBY-V0Q5J".into(),
        page: "auth.openai.com/codex/device".into(),
        lasts: "14 min".into(),
        opened,
    };
    assert_eq!(one.step(), Some(shown(false)));
    one.model.reopen();
    assert_eq!(one.step(), Some(shown(true)));
    one.opened.runtime.adjust(1_000);
    assert_eq!(one.step(), Some(shown(true)), "still opened as it is asked");
    one.model.back();
    one.run();
    assert_eq!(one.asked("CancelAccountSignIn", "flowId"), ["flow_account"]);
    assert!(matches!(one.step(), Some(Step::Choose { .. })));
    // Signed in again: back to its line, nothing to name.
    one.model.way(Way::Browser);
    one.opened.calls.answer("GetAccountSignIn", |_| {
        Ok(json!({ "state": "done", "who": null, "plan": null }))
    });
    one.run();
    assert_eq!(one.step(), None);
    assert!(one.asked("RemoveAccount", "accountId").is_empty());
}

#[test]
fn a_sign_in_left_while_it_started_is_stopped_once_it_has_and_its_account_goes() {
    let one = signing(json!(["browser"]), vec![usual()]);
    one.opened.calls.hold("StartAccountSignIn");
    one.model.add("codex");
    one.model.way(Way::Browser);
    one.run();
    one.model.cancel();
    assert_eq!(one.step(), None, "at once");
    one.run();
    assert_eq!(one.asked("RemoveAccount", "accountId"), ["acc_added"]);
    one.opened.calls.let_go("StartAccountSignIn");
    one.run();
    assert_eq!(one.asked("CancelAccountSignIn", "flowId"), ["flow_account"]);
}

#[test]
fn an_account_named_is_kept_however_soon_the_screen_closes_after() {
    let one = signing(json!(["browser"]), vec![usual()]);
    one.opened.calls.answer("GetAccountSignIn", |_| {
        Ok(json!({ "state": "done", "who": null, "plan": null }))
    });
    one.model.add("codex");
    one.model.way(Way::Browser);
    one.run();
    // The agents' next read never comes back before the screen closes.
    one.opened.calls.hold("Status");
    one.model.done("weekend");
    one.run();
    one.model.cancel();
    one.run();
    assert!(one.asked("RemoveAccount", "accountId").is_empty());
}

#[test]
fn goes_back_to_the_ways_in_removing_the_account_made_signed_out_or_not() {
    let one = signing(json!([]), vec![usual()]);
    one.opened.calls.answer("RemoveAccount", |asked| {
        if asked["anyway"] == json!(true) {
            return Ok(Value::Null);
        }
        Err(Failed::of(ApiError::new(
            "SignOutFailed",
            "Not signed out.",
        )))
    });
    one.model.add("codex");
    one.model.way(Way::Terminal);
    one.run();
    one.model.reopen();
    one.run();
    assert_eq!(one.asked("SignInAccount", "accountId").len(), 2);
    one.model.back();
    one.run();
    let removed = one.opened.calls.made_of("RemoveAccount");
    assert_eq!(removed.len(), 2);
    assert_eq!(removed[1]["anyway"], json!(true));
    assert!(matches!(one.step(), Some(Step::Choose { .. })));
}

#[test]
fn says_what_stopped_a_new_account_and_removes_one_made_after_the_sign_in_was_left() {
    let one = signing(json!([]), vec![usual()]);
    one.opened.calls.answer("AddAccount", |_| {
        Err(Failed::of(ApiError::new(
            "AccountFailed",
            "No room for another folder.",
        )))
    });
    one.model.add("codex");
    one.model.way(Way::Terminal);
    one.run();
    assert_eq!(
        one.step(),
        Some(Step::Failed {
            said: "No room for another folder.".into()
        })
    );
    one.model.back();
    one.opened.calls.answer("AddAccount", |_| {
        Ok(account("acc_late", "Account 2", "signed_out"))
    });
    one.opened.calls.hold("AddAccount");
    one.model.way(Way::Terminal);
    one.run();
    one.model.cancel();
    one.opened.calls.let_go("AddAccount");
    one.run();
    assert_eq!(one.asked("RemoveAccount", "accountId"), ["acc_late"]);
    assert!(one.asked("SignInAccount", "accountId").is_empty());
}

#[test]
fn adds_a_folder_a_switcher_made_or_one_the_person_picks() {
    let one = signing(json!([]), vec![usual()]);
    one.opened.calls.answer("AddAccount", |asked| {
        let mut made = account("acc_added", asked["name"].as_str().unwrap(), "signed_in");
        made["paidBy"] = json!("key");
        Ok(made)
    });
    one.model.add("codex");
    one.run();
    one.model.way(Way::Folder);
    assert_eq!(one.step(), Some(Step::Folders));
    one.model.adopt("grant_work");
    one.run();
    assert_eq!(one.asked("AddAccount", "grant"), ["grant_work"]);
    // Already signed in there: straight to its name.
    assert_eq!(
        one.step(),
        Some(Step::Named {
            name: "work".into(),
            who: None,
            paid: Some("per use".into()),
            saving: false,
        })
    );
    one.model.done("work");
    one.run();
    one.model.add("codex");
    one.model.way(Way::Folder);
    one.model.choose_folder();
    one.run();
    assert_eq!(
        one.asked("AddAccount", "grant"),
        ["grant_work", "grant_chosen"]
    );
    one.model.cancel();
    one.run();
    assert_eq!(one.asked("RemoveAccount", "accountId"), ["acc_added"]);
}

#[test]
fn signs_an_account_in_again_in_terminal_or_says_the_line_to_run() {
    let one = signing(
        json!([]),
        vec![usual(), account("acc_x", "x", "signed_out")],
    );
    one.opened.calls.answer("SignInAccount", |_| {
        Ok(json!({ "line": "CODEX_HOME=/x codex login", "opened": false }))
    });
    one.model.again("codex", "acc_x");
    one.run();
    assert!(
        matches!(one.step(), Some(Step::Terminal { line, opened: false, .. }) if line == "CODEX_HOME=/x codex login")
    );
    one.kept.borrow_mut()[1] = account("acc_x", "x", "signed_in");
    one.model.check();
    one.run();
    assert_eq!(one.step(), None, "back to its line");
}
