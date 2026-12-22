//! What an empty workspace's welcome reads from the workspace (`workspaceWelcome.test.ts`): what work there needs, and a
//! repository's address pasted.

use std::collections::BTreeSet;

use althar_contract::{ConnectionList, Machine, Status};
use althar_window::features::start::workspace_needs::{Need, Stands, needs_of, pasted_repository};
use serde_json::{Value, json};

fn agent(id: &str, name: &str, with: Value) -> Value {
    let mut agent = json!({
        "id": id, "name": name, "installed": true, "version": "2.1.3", "kept": false, "download": null,
        "login": format!("{id} login"), "guide": null, "problem": null, "signIn": "signed_in",
        "addsAccounts": true, "ways": [], "accounts": [],
    });
    for (key, value) in with.as_object().unwrap() {
        agent[key] = value.clone();
    }
    agent
}

fn status(agents: &[Value]) -> Status {
    serde_json::from_value(json!({ "apiVersion": 1, "appVersion": "fixture", "agents": agents }))
        .unwrap()
}

fn machine(git: Option<&str>) -> Machine {
    serde_json::from_value(json!({
        "system": "Ubuntu 24.04.1 LTS", "cores": 8, "memory": 34359738368u64, "disk": null, "git": git,
    }))
    .unwrap()
}

fn list(connected: bool) -> ConnectionList {
    let connection = json!({
        "id": "conn_1", "product": "github", "name": "GitHub", "webUrl": "https://github.com",
        "account": { "login": "you", "name": "You" }, "auth": "device_flow", "state": "ready",
    });
    serde_json::from_value(json!({
        "connections": if connected { vec![connection] } else { vec![] },
        "products": [], "places": [], "cursor": 0,
    }))
    .unwrap()
}

fn needs(
    agents: &[Value],
    git: Option<&str>,
    list: Option<ConnectionList>,
    connects: bool,
) -> Vec<Need> {
    let (status, machine) = (status(agents), machine(git));
    needs_of(
        Some(&status),
        Some(&machine),
        list.as_ref(),
        connects,
        &BTreeSet::new(),
    )
    .unwrap()
}

fn named(needs: &[Need]) -> Vec<(&str, &'static str)> {
    let state = |stands: &Stands| match stands {
        Stands::Unchecked { .. } => "unchecked",
        Stands::SignedOut { .. } => "signedOut",
        Stands::Missing { .. } => "missing",
        Stands::Connect => "connect",
        Stands::Ready { .. } => "ready",
    };
    (needs.iter())
        .map(|need| (need.name.as_str(), state(&need.stands)))
        .collect()
}

fn claude(with: Value) -> Value {
    agent("claude-code", "Claude Code", with)
}

fn codex(with: Value) -> Value {
    agent("codex", "Codex", with)
}

#[test]
fn is_nothing_until_its_agents_are_read() {
    assert_eq!(
        needs_of(None, Some(&machine(None)), None, false, &BTreeSet::new()),
        None
    );
}

#[test]
fn lists_its_agents_git_and_its_code_hosts_what_isnt_ready_first() {
    let out = [claude(json!({})), codex(json!({ "signIn": "signed_out" }))];
    let needs = needs(&out, Some("2.43.0"), Some(list(true)), false);
    assert_eq!(
        named(&needs),
        [
            ("Codex", "signedOut"),
            ("Claude Code", "ready"),
            ("git", "ready"),
            ("GitHub", "ready")
        ]
    );
    assert_eq!(
        needs[0].stands,
        Stands::SignedOut {
            command: "codex login".into()
        }
    );
    assert_eq!(
        needs[3].stands,
        Stands::Ready {
            note: Some("as you".into())
        }
    );
}

#[test]
fn offers_github_and_gitlab_where_it_has_no_code_host_and_the_window_can_connect_one() {
    let out = [claude(json!({})), codex(json!({ "signIn": "signed_out" }))];
    let offered = needs(&out, Some("2.43.0"), Some(list(false)), true);
    assert_eq!(
        named(&offered),
        [
            ("Codex", "signedOut"),
            ("GitHub", "connect"),
            ("GitLab", "connect"),
            ("Claude Code", "ready"),
            ("git", "ready"),
        ]
    );
    // Connected to one, or where the window can't connect one, or before its connections are read: none is offered.
    for (list, connects) in [
        (Some(list(true)), true),
        (Some(list(false)), false),
        (None, true),
    ] {
        let needs = needs(&out, Some("2.43.0"), list, connects);
        assert!(needs.iter().all(|need| need.stands != Stands::Connect));
    }
}

#[test]
fn says_how_to_install_agents_where_none_is_and_git_where_theres_none() {
    let away = |guide: &str| json!({ "installed": false, "guide": guide });
    let agents = [
        claude(away("https://example.com/claude")),
        codex(away("https://example.com/codex")),
    ];
    let needs = needs(&agents, None, None, false);
    assert_eq!(
        named(&needs),
        [
            ("Claude Code", "missing"),
            ("Codex", "missing"),
            ("git", "missing")
        ]
    );
    let guide = Some("https://example.com/claude".to_owned());
    assert_eq!(needs[0].stands, Stands::Missing { guide });
}

#[test]
fn says_why_an_agent_couldnt_be_checked_and_never_ticks_one_whose_sign_in_wasnt_read() {
    for (with, why) in [
        (
            json!({ "problem": "It didn’t answer." }),
            "It didn’t answer.",
        ),
        (json!({ "signIn": "unknown" }), "Sign-in not checked"),
    ] {
        let status = status(&[claude(with)]);
        let needs = needs_of(Some(&status), None, None, false, &BTreeSet::new()).unwrap();
        assert_eq!(needs.len(), 1);
        assert_eq!(needs[0].stands, Stands::Unchecked { why: why.into() });
    }
}

#[test]
fn takes_a_web_or_ssh_address_with_an_owner_and_a_name_pasted() {
    let pasted = |text| pasted_repository(text).map(|at| (at.host, at.path));
    let is = |host: &str, path: &str| Some((host.to_owned(), path.to_owned()));
    assert_eq!(
        pasted("https://github.com/acme/site"),
        is("github.com", "acme/site")
    );
    assert_eq!(
        pasted(" git@gitlab.com:acme/infra/api.git "),
        is("gitlab.com", "acme/infra/api")
    );
    // Never words that happen to have a colon, or an address with no repository.
    for text in ["todo: fix/this", "https://github.com/acme", "meeting notes"] {
        assert_eq!(pasted(text), None);
    }
}
