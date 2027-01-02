//! What this computer has that the workspace hasn't, named and added at the head of its MCP servers and skills (the
//! renderer's `FromThisComputer`, as `toolSettings.test.tsx` tests it).

mod support;

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use althar_client::elsewhere::model::{OwnSkill, ServerHere};
use althar_contract::SyncedAgent;
use althar_window::features::settings::agent_tools::Tool;
use althar_window::features::settings::from_this_computer::{FromThisComputer, added_to};
use althar_window::host::{ServersAdded, ToolsHere};
use althar_window::shared::words::device;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::json;

use support::{Opened, opened};

type Asked = (Vec<String>, Vec<SyncedAgent>);

/// This computer, with what each press comes to, given as the test says.
#[derive(Default)]
struct Own {
    servers: Vec<ServerHere>,
    skills: Vec<OwnSkill>,
    asked: RefCell<Vec<Asked>>,
    comes: RefCell<VecDeque<async_channel::Receiver<ServersAdded>>>,
}

impl ToolsHere for Own {
    fn servers(&self) -> BoxedLocal<Vec<ServerHere>> {
        let servers = self.servers.clone();
        async move { servers }.boxed_local()
    }

    fn add_servers(
        &self,
        names: Vec<String>,
        agents: Vec<SyncedAgent>,
    ) -> BoxedLocal<ServersAdded> {
        self.asked.borrow_mut().push((names, agents));
        let comes = self
            .comes
            .borrow_mut()
            .pop_front()
            .expect("a press the test expects");
        async move { comes.recv().await.expect("the test says") }.boxed_local()
    }

    fn skills(&self) -> BoxedLocal<Vec<OwnSkill>> {
        let skills = self.skills.clone();
        async move { skills }.boxed_local()
    }
}

fn server(name: &str, reads: &[&str]) -> ServerHere {
    ServerHere {
        name: name.to_owned(),
        reads: reads.iter().map(|one| (*one).to_owned()).collect(),
    }
}

fn line(opened: &Opened, kind: Tool, own: &Rc<Own>) -> Rc<FromThisComputer> {
    let made = FromThisComputer::new(
        kind,
        opened.workspace.clone(),
        own.clone(),
        "studio".to_owned(),
        &opened.scope,
    );
    opened.runtime.run();
    made
}

#[test]
fn names_the_servers_its_agents_dont_have_and_adds_them_once_the_person_says_so() {
    let opened = opened();
    let own = Rc::new(Own {
        servers: vec![
            server("linear", &[]),
            server("github", &["GITHUB_TOKEN"]),
            server("sentry", &[]),
        ],
        ..Own::default()
    });
    let mut presses = Vec::new();
    for _ in 0..3 {
        let (said, comes) = async_channel::bounded(1);
        own.comes.borrow_mut().push_back(comes);
        presses.push(said);
    }
    let model = line(&opened, Tool::Server, &own);
    let there = HashSet::from(["linear"]);
    let shown = model.line(&there).expect("a line");
    let this = device().this;
    assert_eq!(
        shown.label,
        format!("2 MCP servers on {this} aren’t on studio")
    );
    assert_eq!(shown.names, ["github", "sentry"]);
    assert_eq!(
        shown.note.as_deref(),
        Some("github reads GITHUB_TOKEN: set it on studio too.")
    );
    assert_eq!(shown.add.as_deref(), Some("Add to studio"));

    // Said no: offered again, nothing said wrong.
    let claude = vec![SyncedAgent::Claude];
    let read = Rc::new(RefCell::new(0));
    let press = || {
        let reads = read.clone();
        model.add(&there, claude.clone(), move || *reads.borrow_mut() += 1);
    };
    press();
    let going = model.line(&there).expect("a line");
    assert_eq!(
        (going.title.as_str(), going.add),
        ("Adding to studio…", None)
    );
    assert_eq!(going.names, ["github", "sentry"], "said at once");
    opened.runtime.run();
    let no = ServersAdded {
        cancelled: true,
        failed: Vec::new(),
    };
    presses[0].try_send(no).unwrap();
    opened.runtime.run();
    assert_eq!(model.line(&there), Some(shown.clone()));

    // What it didn't take, in words, and offered again.
    press();
    opened.runtime.run();
    let failed = ServersAdded {
        cancelled: false,
        failed: vec!["Its command isn’t there.".to_owned()],
    };
    presses[1].try_send(failed).unwrap();
    opened.runtime.run();
    let wrong = model.line(&there).expect("a line");
    assert_eq!(
        (wrong.note.as_deref(), wrong.failed, wrong.add.is_some()),
        (Some("Its command isn’t there."), true, true)
    );

    // Taken: the line goes before the workspace's list is read again.
    press();
    opened.runtime.run();
    presses[2].try_send(ServersAdded::default()).unwrap();
    opened.runtime.run();
    assert_eq!(model.line(&there), None);
    let names = || vec!["github".to_owned(), "sentry".to_owned()];
    assert_eq!(*own.asked.borrow(), vec![(names(), claude.clone()); 3]);
    assert_eq!(*read.borrow(), 3, "read again after each");
}

#[test]
fn counts_the_rest_past_eight_and_gives_opencode_a_server_where_no_agent_is_signed_in() {
    let opened = opened();
    let names: Vec<String> = (1..=10).map(|one| format!("s{one}")).collect();
    let own = Rc::new(Own {
        servers: names.iter().map(|name| server(name, &[])).collect(),
        ..Own::default()
    });
    let shown = line(&opened, Tool::Server, &own)
        .line(&HashSet::new())
        .expect("a line");
    assert_eq!(
        (shown.names.len(), shown.more.is_some(), shown.note),
        (7, true, None)
    );
    assert_eq!(added_to(Vec::new()), [SyncedAgent::Opencode]);
}

#[test]
fn adds_a_skill_at_the_commit_approved_here_and_only_with_the_files_approved_here() {
    let opened = opened();
    let (approved, hash) = ("a".repeat(40), "b".repeat(64));
    let skill = |name: &str| OwnSkill {
        name: name.to_owned(),
        repo: "acme/agent-skills".to_owned(),
        subpath: format!("skills/{name}"),
        sha: approved.clone(),
        tree_hash: hash.clone(),
    };
    let own = Rc::new(Own {
        skills: vec![skill("pdf"), skill("release-notes"), skill("rewritten")],
        ..Own::default()
    });
    let given = hash.clone();
    opened.calls.answer("StageSkill", move |asked| {
        let subpath = asked["subpath"].as_str().unwrap_or_default();
        let hash = if subpath.ends_with("rewritten") { "e".repeat(64) } else { given.clone() };
        Ok(json!({
            "id": subpath, "name": subpath, "description": null, "license": null, "files": [], "findings": [],
            "changes": [], "installable": true, "installed": null, "instructions": "", "treeHash": hash,
            "source": { "kind": "github", "repo": asked["repo"], "ref": asked["ref"], "sha": asked["ref"], "subpath": subpath },
        }))
    });
    opened.calls.answer("ApproveSkill", |_| {
        Ok(json!({
            "id": "sk_1", "name": "release-notes", "source": "github", "active": true, "canRollBack": false,
            "description": null, "license": null, "ref": null, "repo": null, "review": "reviewed", "sha": null,
            "subpath": null, "treeHash": "",
        }))
    });
    let model = line(&opened, Tool::Skill, &own);
    let there = HashSet::from(["pdf"]);
    let shown = model.line(&there).expect("a line");
    let this = device().this;
    assert_eq!(shown.label, format!("2 skills on {this} aren’t on studio"));
    model.add(&there, Vec::new(), || {});
    opened.runtime.run();
    let staged = opened.calls.made_of("StageSkill");
    assert_eq!(
        (staged.len(), &staged[0]["ref"], &staged[0]["subpath"]),
        (2, &json!(approved), &json!("skills/release-notes"))
    );
    let put = opened.calls.made_of("ApproveSkill");
    assert_eq!(
        (put.len(), &put[0]["subpath"]),
        (1, &json!("skills/release-notes"))
    );
    let left = model.line(&there).expect("a line");
    assert_eq!(left.names, ["rewritten"]);
    let why = left.note.expect("why");
    assert!(
        why.contains("rewritten isn’t on GitHub as you approved it here"),
        "{why}"
    );
}
