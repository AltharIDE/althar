//! The walk in to a service (the renderer's `features/connections/useConnect.ts` and the words of `ConnectFlow.tsx`, as
//! `outside.test.tsx` tests them).

mod support;

use std::cell::Cell;
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{ApiError, Service};
use althar_window::features::connections::card::{
    Can, FixPress, check_lines, first_no, fix_of, step_title, token_shown, way_words,
};
use althar_window::features::connections::walk::{Connect, Opens, Shown};
use althar_window::features::connections::ways::StepKind;
use althar_window::host::FakeHost;
use serde_json::{Value, json};

use support::{Opened, opened};

const TOKEN_PAGE: &str =
    "https://github.com/settings/personal-access-tokens/new?name=Althar+for+kestrel";
const HERE: &str = "this Mac";

fn product(product: &str, service: &str, hosted: Option<&str>) -> Value {
    json!({
        "product": product, "service": service, "name": service, "host": false, "tracker": true, "hostedUrl": hosted,
        "selfHosted": false, "browserSignIn": false, "tokenNeeds": null, "tokenPrefixes": [], "tokenHelpForKey": null,
        "keyChecks": [],
    })
}

fn github(browser: bool) -> Value {
    let mut one = product("github", "github", Some("https://github.com"));
    one["host"] = json!(true);
    one["selfHosted"] = json!(true);
    one["browserSignIn"] = json!(browser);
    one["tokenPrefixes"] = json!(["github_pat_", "ghp_"]);
    one
}

fn connection() -> Value {
    json!({
        "id": "conn1", "product": "github", "name": "GitHub", "webUrl": "https://github.com",
        "account": { "login": "you", "name": "You" }, "auth": "device_flow", "state": "ready",
    })
}

fn guide(service: &str, product: &str, web_url: &str, page: &str) -> Value {
    json!({
        "service": service, "places": [], "clis": [], "email": null,
        "tokenPages": [{ "product": product, "webUrl": web_url, "url": page }],
    })
}

fn github_guide() -> Value {
    let mut one = guide("github", "github", "https://github.com", TOKEN_PAGE);
    one["places"] = json!([{
        "product": "github", "webUrl": "https://github.com", "project": "kestrel", "remote": "origin",
        "repositories": ["northwind/kestrel-api"],
    }]);
    one["clis"] = json!([{
        "product": "github", "webUrl": "https://github.com", "tool": "gh", "account": "you",
        "scopes": ["repo", "workflow", "read:org"],
    }]);
    one
}

/// GitHub's check, all of it well but the lines named, each with why.
fn check(no: &[(&str, Value)]) -> Value {
    let lines: Vec<Value> = [
        ("account", Some("you")),
        ("reach", Some("northwind")),
        ("push", None),
        ("changes", None),
        ("checks", None),
        ("issues", None),
    ]
    .into_iter()
    .map(|(need, fact)| {
        let reason = no
            .iter()
            .find(|(one, _)| *one == need)
            .map(|(_, reason)| reason);
        json!({
            "need": need, "state": if reason.is_some() { "no" } else { "ok" },
            "fact": if reason.is_some() { None } else { fact }, "count": null, "reason": reason,
        })
    })
    .collect();
    json!({
        "connectionId": "conn1", "lines": lines, "expiresAt": "2027-01-21T10:00:00.000Z", "renews": false,
        "settings": "https://github.com/settings/personal-access-tokens",
    })
}

fn refused(reason: &str, message: &str, why: Option<&str>) -> Failed {
    let mut error = json!({ "_tag": "ApiError", "reason": reason, "message": message });
    if let Some(why) = why {
        error["why"] = json!(why);
    }
    Failed::of(serde_json::from_value::<Box<ApiError>>(error).expect("an error the workspace says"))
}

struct Walking {
    opened: Opened,
    host: FakeHost,
    model: Rc<Connect>,
    closed: Rc<Cell<bool>>,
}

/// What the workspace answers: GitHub to connect, gh signed in, and a token that can do everything.
fn workspace() -> Opened {
    let opened = opened();
    listing(&opened, vec![github(false)], vec![]);
    answers(&opened, "GetConnectGuide", github_guide());
    for tag in ["ConnectToken", "ConnectCli"] {
        answers(&opened, tag, connection());
    }
    answers(&opened, "CheckConnection", check(&[]));
    opened.calls.accept("CancelSignIn");
    opened
}

fn listing(opened: &Opened, products: Vec<Value>, connections: Vec<Value>) {
    answers(
        opened,
        "ListConnections",
        json!({ "cursor": 2, "connections": connections, "products": products, "places": [] }),
    );
}

fn answers(opened: &Opened, tag: &str, answer: Value) {
    opened.calls.answer(tag, move |_| Ok(answer.clone()));
}

/// Answers each call of `tag` in turn, the last again after it.
fn in_turn(opened: &Opened, tag: &str, answers: Vec<Result<Value, Failed>>) {
    let at = Cell::new(0);
    opened.calls.answer(tag, move |_| {
        let now = at.get().min(answers.len() - 1);
        at.set(at.get() + 1);
        answers[now].clone()
    });
}

fn walk_on(opened: Opened, service: Service, again: Option<&str>) -> Walking {
    let host = FakeHost::default();
    let closed = Rc::new(Cell::new(false));
    let ends = closed.clone();
    let model = Connect::new(
        opened.workspace.clone(),
        Rc::new(host.clone()),
        Opens {
            service,
            again: again.map(str::to_owned),
            server: false,
        },
        &opened.scope,
        move || ends.set(true),
    );
    let one = Walking {
        opened,
        host,
        model,
        closed,
    };
    one.run();
    one
}

impl Walking {
    /// Runs what is under way, as the card draws it.
    fn run(&self) {
        self.opened.runtime.run();
        self.model.settle();
        self.opened.runtime.run();
    }

    fn shown(&self) -> Shown {
        self.model.shown()
    }

    /// The heading the card shows.
    fn title(&self) -> String {
        let shown = self.shown();
        match &shown.way {
            Some((way, step)) => step_title(&shown, *step, way),
            None => "The ways".to_owned(),
        }
    }

    /// Takes the way whose option says `title`.
    fn takes(&self, title: &str) {
        let shown = self.shown();
        let way = shown
            .ways
            .iter()
            .find(|way| way_words(way, &shown, HERE).0 == title)
            .unwrap_or_else(|| panic!("no way in called {title}"));
        self.model.choose(&way.id);
    }

    fn pastes(&self, token: &str) {
        self.model.set_token(token);
        self.model.submit_token();
    }

    fn pages(&self) -> Vec<String> {
        self.host.opened.borrow().clone()
    }

    /// What `tag` was asked, without its commands' ids.
    fn made(&self, tag: &str) -> Vec<Value> {
        let mut made = self.opened.calls.made_of(tag);
        for asked in &mut made {
            if let Some(asked) = asked.as_object_mut() {
                asked.remove("commandId");
            }
        }
        made
    }

    fn fixes(&self) -> Vec<FixPress> {
        let shown = self.shown();
        let product = shown.instance.as_ref().expect("a place").product;
        fix_of(&shown, first_no(&shown).expect("what it can't do"), product).presses
    }
}

#[test]
fn offers_each_way_in_with_where_it_is_kept() {
    let one = walk_on(workspace(), Service::Github, None);
    assert_eq!(
        one.made("GetConnectGuide"),
        [json!({ "service": "github" })]
    );
    let shown = one.shown();
    let said: Vec<_> = shown
        .ways
        .iter()
        .map(|way| way_words(way, &shown, HERE))
        .collect();
    assert_eq!(
        said,
        [
            (
                "Use gh’s sign-in".to_owned(),
                "Signed in as you on this Mac".to_owned()
            ),
            (
                "Make a token".to_owned(),
                "On GitHub’s token page, opened filled in".to_owned()
            ),
        ]
    );
    assert!(shown.server_way.is_some());
}

#[test]
fn makes_a_token_notices_it_on_the_clipboard_as_the_window_comes_back_and_says_what_it_can_do() {
    let token = "github_pat_11ABXDEFGHIJKLMNOPQRSTUVWX7Qx";
    let one = walk_on(workspace(), Service::Github, None);
    one.takes("Make a token");
    assert_eq!(one.title(), "Make a token on GitHub", "at once");
    one.model.open(TOKEN_PAGE);
    assert_eq!(one.pages(), [TOKEN_PAGE]);
    // Back from GitHub with the token copied: the clipboard is read, and offers it.
    *one.host.clipboard.borrow_mut() = Some(token.to_owned());
    one.model.came_forward();
    one.run();
    assert_eq!(one.title(), "Paste the token");
    assert_eq!(one.shown().clip.as_deref(), Some(token));
    assert_eq!(token_shown(token), "github_pat_11ABX····7Qx");
    one.model.take_clip();
    one.run();
    assert_eq!(
        one.made("ConnectToken"),
        [json!({ "product": "github", "token": token, "webUrl": "https://github.com" })]
    );
    assert_eq!(one.title(), "Connected as you");
    assert_eq!(
        one.made("CheckConnection"),
        [json!({ "connectionId": "conn1" })]
    );
    let shown = one.shown();
    let lines = check_lines(&shown, shown.instance.as_ref().expect("a place").product);
    assert!(lines.iter().all(|line| line.state == Can::Can));
    let said: Vec<_> = lines.iter().map(|line| line.text.as_str()).collect();
    assert!(said.contains(&"Reaches northwind/kestrel-api"), "{said:?}");
    assert!(
        said.contains(&"Open, update and merge pull requests"),
        "{said:?}"
    );
    assert!(!one.closed.get());
    one.model.done();
    assert!(one.closed.get());
}

#[test]
fn says_when_the_service_doesnt_take_a_token_and_how_to_give_it_what_it_lacks() {
    let opened = workspace();
    in_turn(
        &opened,
        "ConnectToken",
        vec![
            Err(refused(
                "ConnectorFailed",
                "GitHub no longer takes it.",
                Some("unauthorized"),
            )),
            Err(refused(
                "ConnectorFailed",
                "Althar couldn’t reach GitHub.",
                Some("unreachable"),
            )),
            Ok(connection()),
        ],
    );
    let settings = "https://github.com/settings/personal-access-tokens";
    let lacking = json!({ "kind": "permission", "permission": "Pull requests", "url": settings });
    in_turn(
        &opened,
        "CheckConnection",
        vec![Ok(check(&[("changes", lacking)])), Ok(check(&[]))],
    );
    let one = walk_on(opened, Service::Github, None);
    one.takes("Make a token");
    one.model.paste_myself();
    one.model.submit_token();
    assert_eq!(
        one.shown().token_error.as_deref(),
        Some("Paste the token first")
    );
    one.pastes("github_pat_old");
    one.run();
    assert_eq!(one.title(), "GitHub didn’t take that token");
    assert!(one.shown().refused.is_some());
    one.model.paste_myself();
    // Not reached: said under the field.
    one.pastes("github_pat_new");
    one.run();
    assert_eq!(
        one.shown().token_error.as_deref(),
        Some("Althar couldn’t reach GitHub.")
    );
    one.model.submit_token();
    one.run();
    assert_eq!(one.title(), "This token can’t open pull requests");
    assert_eq!(one.fixes()[0], FixPress::Change(settings.into()));
    one.model.check_again();
    one.run();
    assert_eq!(one.title(), "Connected as you");
    assert_eq!(one.made("CheckConnection").len(), 2);
}

#[test]
fn takes_ghs_sign_in_as_gh_has_it() {
    let opened = workspace();
    let out = "gh isn’t signed in to github.com on this Mac.";
    in_turn(
        &opened,
        "ConnectCli",
        vec![Err(refused("CliSignedOut", out, None)), Ok(connection())],
    );
    let one = walk_on(opened, Service::Github, None);
    one.takes("Use gh’s sign-in");
    assert_eq!(one.title(), "Use gh’s sign-in");
    one.model.take_cli();
    assert!(one.shown().cli_busy, "at once");
    one.run();
    assert_eq!(one.shown().cli_error.as_deref(), Some(out));
    one.model.take_cli();
    one.run();
    assert_eq!(
        one.made("ConnectCli").last(),
        Some(&json!({ "product": "github", "webUrl": "https://github.com" }))
    );
    assert_eq!(one.title(), "Connected as you");
}

#[test]
fn puts_right_what_ghs_sign_in_cant_do_with_a_token_for_the_same_place() {
    let opened = workspace();
    in_turn(
        &opened,
        "CheckConnection",
        vec![
            Ok(check(&[("account", json!({ "kind": "refused" }))])),
            Ok(check(&[])),
        ],
    );
    let one = walk_on(opened, Service::Github, None);
    one.takes("Use gh’s sign-in");
    one.model.take_cli();
    one.run();
    assert_eq!(one.title(), "GitHub didn’t take that token");
    assert!(one.fixes().contains(&FixPress::Remake(TOKEN_PAGE.into())));
    one.model.paste_myself();
    assert!(matches!(one.shown().way, Some((_, StepKind::Paste))));
    // Back from there is where that token is made; back from that, gh's way again.
    assert!(one.model.back());
    assert_eq!(one.title(), "Make a token on GitHub");
    one.model.open_and_paste(TOKEN_PAGE);
    assert_eq!(one.pages(), [TOKEN_PAGE]);
    one.pastes("github_pat_new");
    one.run();
    assert_eq!(
        one.made("ConnectToken"),
        [json!({ "product": "github", "token": "github_pat_new", "webUrl": "https://github.com" })]
    );
    assert_eq!(one.title(), "Connected as you");
    assert!(one.model.back() && one.model.back() && one.model.back());
    assert_eq!(one.title(), "Use gh’s sign-in");
}

#[test]
fn connects_a_companys_own_server_by_its_address_asking_what_answers_there() {
    let opened = workspace();
    let page = "https://git.kestrel.dev/settings/tokens/new";
    opened.calls.answer("FindServer", move |asked| {
        let url = asked["webUrl"].as_str().unwrap_or_default().to_owned();
        Ok(if url.contains("kestrel") {
            json!({ "product": "github", "webUrl": "https://git.kestrel.dev", "reason": null, "tokenPage": page })
        } else {
            json!({ "product": null, "webUrl": url, "reason": "other", "tokenPage": null })
        })
    });
    let one = walk_on(opened, Service::Github, None);
    one.model.choose_server();
    assert_eq!(one.title(), "Your company’s GitHub");
    one.model.set_address("git.example.com");
    one.model.confirm_address();
    one.run();
    assert_eq!(one.title(), "Your company’s GitHub", "nothing to go on to");
    let found = one.shown().found.expect("what answered");
    assert_eq!(found.product, None);
    // Typed, and left to rest: asked without a press.
    one.model.set_address("git.kestrel.dev");
    one.opened.runtime.adjust(1_000);
    one.run();
    assert_eq!(
        one.shown().found.expect("what answered").web_url,
        "https://git.kestrel.dev"
    );
    one.model.confirm_address();
    one.run();
    assert_eq!(one.title(), "Make a token on git.kestrel.dev");
    assert_eq!(
        one.shown().instance.and_then(|at| at.token_page).as_deref(),
        Some(page)
    );
}

#[test]
fn goes_on_once_a_server_pressed_on_before_it_answered_does() {
    let opened = workspace();
    answers(
        &opened,
        "FindServer",
        json!({ "product": "github", "webUrl": "https://git.kestrel.dev", "reason": null, "tokenPage": null }),
    );
    opened.calls.hold("FindServer");
    let one = walk_on(opened, Service::Github, None);
    one.model.choose_server();
    one.model.set_address("git.kestrel.dev");
    one.model.confirm_address();
    one.run();
    assert!(one.shown().finding);
    assert_eq!(one.title(), "Your company’s GitHub");
    while one.opened.calls.let_go("FindServer") {
        one.run();
    }
    assert_eq!(one.title(), "Make a token on git.kestrel.dev");
}

#[test]
fn signs_a_connection_in_again_with_a_new_token_keeping_its_site_and_email() {
    let opened = opened();
    let site = "https://northwind.atlassian.net";
    let mut jira = product("jira_cloud", "jira", None);
    jira["tokenNeeds"] = json!("email");
    jira["tokenPrefixes"] = json!(["ATATT"]);
    let stopped = json!({
        "id": "conn9", "product": "jira_cloud", "name": "Jira", "webUrl": site,
        "account": { "login": "you@northwind.io", "name": "You" }, "auth": "token", "state": "reauth_required",
    });
    listing(&opened, vec![jira], vec![stopped.clone()]);
    let page = "https://id.atlassian.com/manage-profile/security/api-tokens";
    answers(
        &opened,
        "GetConnectGuide",
        guide("jira", "jira_cloud", site, page),
    );
    answers(&opened, "ConnectToken", stopped);
    let line = |need: &str, count: Option<u32>| json!({ "need": need, "state": "ok", "fact": null, "count": count, "reason": null });
    answers(
        &opened,
        "CheckConnection",
        json!({
            "connectionId": "conn9", "expiresAt": null, "renews": false, "settings": page,
            "lines": [line("site", None), line("account", None), line("read", Some(4)), line("comment", None), line("move", None)],
        }),
    );
    let one = walk_on(opened, Service::Jira, Some("conn9"));
    assert_eq!(one.title(), "Make a new API token");
    one.model.paste_myself();
    assert_eq!(one.title(), "Paste the new token");
    one.pastes("ATATTnew");
    one.run();
    assert_eq!(
        one.made("ConnectToken"),
        [json!({ "product": "jira_cloud", "token": "ATATTnew", "connectionId": "conn9" })]
    );
    assert_eq!(one.title(), "Jira is back");
    let shown = one.shown();
    let lines = check_lines(&shown, shown.instance.as_ref().expect("a place").product);
    assert!(
        lines
            .iter()
            .any(|line| line.fact.as_deref() == Some("4 projects")),
        "{lines:?}"
    );
}

#[test]
fn connects_trello_with_the_power_up_key_its_token_is_made_for() {
    let opened = opened();
    let mut trello = product("trello", "trello", Some("https://trello.com"));
    trello["tokenNeeds"] = json!("key");
    trello["tokenPrefixes"] = json!(["ATTA"]);
    trello["tokenHelpForKey"] =
        json!("https://trello.com/1/authorize?response_type=token&key={key}");
    trello["keyChecks"] = json!([
        { "pattern": "^[0-9a-f]{64}$", "says": "That’s the Power-Up’s secret; paste its API key" },
        { "pattern": "^(?![0-9a-f]{32}$)", "says": "An API key is 32 characters" },
    ]);
    listing(&opened, vec![trello], vec![]);
    let admin = "https://trello.com/power-ups/admin";
    answers(
        &opened,
        "GetConnectGuide",
        guide("trello", "trello", "https://trello.com", admin),
    );
    let mut made = connection();
    made["product"] = json!("trello");
    answers(&opened, "ConnectToken", made);
    answers(&opened, "CheckConnection", check(&[]));
    let one = walk_on(opened, Service::Trello, None);
    // One way in: its first step at once.
    assert_eq!(one.title(), "Make a Power-Up key on Trello");
    let key = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
    one.model.set_key(&format!("{key}{key}"));
    one.model.confirm_key();
    assert_eq!(
        one.shown().key_error.as_deref(),
        Some("That’s the Power-Up’s secret; paste its API key")
    );
    one.model.set_key(&key[..31]);
    one.model.confirm_key();
    assert_eq!(
        one.shown().key_error.as_deref(),
        Some("An API key is 32 characters")
    );
    one.model.set_key(key);
    one.model.confirm_key();
    assert_eq!(one.title(), "Allow Althar on Trello");
    one.model.paste_myself();
    one.pastes("ATTAtoken");
    one.run();
    assert_eq!(
        one.made("ConnectToken"),
        [
            json!({ "product": "trello", "token": "ATTAtoken", "webUrl": "https://trello.com", "key": key })
        ]
    );
}

/// GitHub's sign-in in the browser, by a code.
fn browser() -> Opened {
    let opened = workspace();
    listing(&opened, vec![github(true)], vec![]);
    let started = Cell::new(0);
    opened.calls.answer("StartSignIn", move |_| {
        started.set(started.get() + 1);
        Ok(json!({
            "flowId": format!("flow{}", started.get()), "kind": "device", "userCode": "ABCD-1234",
            "verificationUri": "https://github.com/login/device", "expiresAt": "2030-10-11T10:00:00.000Z",
        }))
    });
    answers(&opened, "GetSignIn", json!({ "state": "waiting" }));
    opened
}

#[test]
fn signs_in_in_the_browser_by_a_code_then_lets_githubs_app_into_the_projects_owner() {
    let opened = browser();
    let install = "https://github.com/apps/althar/installations/new";
    let reason = json!({ "kind": "not_installed", "owner": "northwind", "url": install });
    in_turn(
        &opened,
        "CheckConnection",
        vec![Ok(check(&[("reach", reason)])), Ok(check(&[]))],
    );
    let one = walk_on(opened, Service::Github, None);
    one.takes("Continue with GitHub");
    assert_eq!(one.title(), "Type this code on GitHub", "at once");
    one.run();
    assert_eq!(
        one.made("StartSignIn"),
        [json!({ "product": "github", "webUrl": "https://github.com" })]
    );
    assert_eq!(
        one.shown().sign_in.and_then(|on| on.code).as_deref(),
        Some("ABCD-1234")
    );
    assert_eq!(one.pages(), ["https://github.com/login/device"]);
    answers(
        &one.opened,
        "GetSignIn",
        json!({ "state": "done", "connectionId": "conn1" }),
    );
    // Asked a little apart until it is done.
    let mut waited = 0;
    while one.title() == "Type this code on GitHub" && waited < 20 {
        one.opened.runtime.adjust(1_000);
        one.run();
        waited += 1;
    }
    assert_eq!(one.title(), "Let Althar into northwind");
    // Asked again, a little apart, until it is let in.
    waited = 0;
    while one.title() == "Let Althar into northwind" && waited < 20 {
        one.opened.runtime.adjust(1_000);
        one.run();
        waited += 1;
    }
    assert_eq!(one.title(), "Connected as you");
}

#[test]
fn says_how_a_browser_sign_in_ended_starts_it_again_once_and_cancels_one_left() {
    let opened = browser();
    answers(
        &opened,
        "GetSignIn",
        json!({ "state": "ended", "reason": "denied", "message": "Sign-in was declined." }),
    );
    let one = walk_on(opened, Service::Github, None);
    one.takes("Continue with GitHub");
    one.run();
    one.opened.runtime.adjust(10_000);
    one.run();
    assert_eq!(
        one.shown().sign_in.and_then(|on| on.ended).as_deref(),
        Some("Sign-in was declined.")
    );
    answers(&one.opened, "GetSignIn", json!({ "state": "waiting" }));
    one.model.retry_sign_in();
    one.run();
    assert!(one.shown().sign_in.is_some_and(|on| on.code.is_some()));
    assert_eq!(one.made("StartSignIn").len(), 2);
    one.model.another_way();
    one.run();
    assert!(one.shown().way.is_none());
    assert_eq!(
        one.made("CancelSignIn").last(),
        Some(&json!({ "flowId": "flow2" }))
    );
}

#[test]
fn drops_what_answers_late_for_a_way_a_token_or_a_sign_in_left_behind() {
    let opened = browser();
    opened.calls.hold("ConnectToken");
    opened.calls.hold("CheckConnection");
    opened.calls.hold("StartSignIn");
    let one = walk_on(opened, Service::Github, None);
    let calls = &one.opened.calls;
    let token = |token: &str| {
        one.takes("Make a token");
        one.model.paste_myself();
        one.pastes(token);
        one.run();
    };

    // A token sent, and the way left before GitHub answers: its answer doesn't move gh's way on.
    token("github_pat_first");
    assert!(one.model.back() && one.model.back());
    one.takes("Use gh’s sign-in");
    assert!(calls.let_go("ConnectToken"));
    one.run();
    assert_eq!(one.title(), "Use gh’s sign-in");

    // A check left for another token: its late answer isn't the new token's.
    assert!(one.model.back());
    token("github_pat_second");
    assert!(calls.let_go("ConnectToken"));
    one.run();
    assert_eq!(one.title(), "Checking what it can do");
    assert!(one.model.back());
    one.pastes("github_pat_third");
    one.run();
    assert!(calls.let_go("ConnectToken"));
    one.run();
    let no = check(&[("account", json!({ "kind": "refused" }))]);
    in_turn(&one.opened, "CheckConnection", vec![Ok(no), Ok(check(&[]))]);
    assert!(calls.let_go("CheckConnection"));
    one.run();
    assert_eq!(one.title(), "Checking what it can do");
    assert!(calls.let_go("CheckConnection"));
    one.run();
    assert_eq!(one.title(), "Connected as you");

    // A browser sign-in left while it starts, and started again: the first is cancelled, the second shown.
    assert!(one.model.back() && one.model.back() && one.model.back());
    one.takes("Continue with GitHub");
    one.run();
    assert!(one.model.back());
    one.takes("Continue with GitHub");
    one.run();
    assert_eq!(one.made("StartSignIn").len(), 2);
    assert!(calls.let_go("StartSignIn"));
    one.run();
    assert_eq!(
        one.made("CancelSignIn").last(),
        Some(&json!({ "flowId": "flow1" }))
    );
    assert!(one.shown().sign_in.is_none_or(|on| on.code.is_none()));
    assert!(calls.let_go("StartSignIn"));
    one.run();
    assert!(one.shown().sign_in.is_some_and(|on| on.code.is_some()));
    // The walk goes: the sign-in under way is stopped.
    one.model.close();
    one.run();
    assert_eq!(
        one.made("CancelSignIn").last(),
        Some(&json!({ "flowId": "flow2" }))
    );
    assert!(!one.closed.get());
}
