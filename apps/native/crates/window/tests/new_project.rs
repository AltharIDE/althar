//! A new project's view model (the renderer's `features/newProject`, as `newProject.test.tsx` and
//! `newProjectDraft.test.tsx` test it through the page): what is chosen, what Create will do, and each part done once.

mod support;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{ApiError, ProjectInk, ProjectSummary};
use althar_store::testing::FakeWorkspace;
use althar_window::features::new_project::draft::{DraftFix, DraftIssues, Way};
use althar_window::features::new_project::model::{Finding, NewProjectModel};
use althar_window::features::new_project::setup::Home;
use althar_window::host::{ClonePlace, FakeHost, FoundRepositories, FoundRepository};
use althar_window::shared::words::{device, ink_for};
use serde_json::{Value, json};

use support::{Opened, opened, opened_as};

fn repo(path: &str, remote: Option<&str>) -> Value {
    json!({
        "path": path, "folder": null, "name": path.rsplit('/').next(), "branch": "main", "remote": remote, "commits": true,
    })
}

/// Each grant reads as the folder it stands for.
fn reading(grant: &str) -> Value {
    let one = |kind: &str, name: &str, repositories: Vec<Value>| json!({ "kind": kind, "name": name, "repositories": repositories, "project": null });
    match grant {
        "found:f-app" => one(
            "repository",
            "app",
            vec![repo(
                "/Users/me/code/northwind/app",
                Some("git@github.com:northwind-co/app.git"),
            )],
        ),
        "local" => one(
            "repository",
            "tidepool",
            vec![repo("/Users/me/code/tidepool", None)],
        ),
        "unborn" => {
            let mut fresh = repo("/Users/me/code/fresh", None);
            fresh["commits"] = json!(false);
            one("repository", "fresh", vec![fresh])
        }
        "files" | "empty" => {
            let mut folder = one("folder", grant, vec![]);
            folder["empty"] = json!(grant == "empty");
            folder["path"] = json!(format!("/Users/me/code/{grant}"));
            folder
        }
        "kestrel" => {
            let mut kestrel = one(
                "repository",
                "kestrel",
                vec![repo("/Users/me/code/kestrel", None)],
            );
            kestrel["removed"] = json!({ "id": "p-removed", "name": "kestrel" });
            kestrel
        }
        "halyard" => {
            let mut gateway = one(
                "repository",
                "gateway",
                vec![repo("/Users/me/code/halyard/gateway", None)],
            );
            gateway["project"] = json!({ "id": "p2", "name": "halyard" });
            gateway
        }
        "inside" => {
            let mut mono = repo("/Users/me/code/mono", None);
            mono["folder"] = json!("packages/web");
            one("inside", "web", vec![mono])
        }
        _ => one(
            "repository",
            "ops",
            vec![repo(
                "/Users/me/code/northwind/ops",
                Some("git@gitlab.com:northwind/ops.git"),
            )],
        ),
    }
}

fn found(id: &str, name: &str, place: &str) -> FoundRepository {
    FoundRepository {
        id: id.into(),
        name: name.into(),
        place: place.into(),
        branch: Some("main".into()),
        worked: 0,
    }
}

fn host(picks: &[&[&str]]) -> FakeHost {
    let host = FakeHost {
        found: Some(FoundRepositories {
            looked_in: vec!["~/code".into()],
            repositories: vec![
                found("f-app", "app", "~/code/northwind/app"),
                found("f-tide", "tidepool-old", "~/code/tidepool-old"),
            ],
        }),
        clone_place: Some(ClonePlace {
            grant: "code".into(),
            place: "~/code".into(),
        }),
        place: Some("code".into()),
        ..FakeHost::default()
    };
    *host.picks_several.borrow_mut() = picks
        .iter()
        .map(|press| press.iter().map(|one| (*one).to_owned()).collect())
        .collect();
    host
}

fn product(product: &str, url: &str, code: bool) -> Value {
    json!({
        "product": product, "service": product, "name": product, "host": code, "tracker": true, "hostedUrl": url,
        "selfHosted": false, "browserSignIn": false, "tokenNeeds": null, "tokenPrefixes": [], "tokenHelpForKey": null,
        "keyChecks": [],
    })
}

fn connection(id: &str, product: &str, name: &str, url: &str) -> Value {
    json!({
        "id": id, "product": product, "name": name, "webUrl": url, "account": { "login": "you", "name": "You" },
        "auth": "token", "state": "ready",
    })
}

/// GitHub connected as you, and Linear: what a person with both has.
fn both() -> Vec<Value> {
    vec![
        connection("conn1", "github", "GitHub", "https://github.com"),
        connection("lin1", "linear", "Linear", "https://linear.app"),
    ]
}

fn summary(id: &str, name: &str) -> Value {
    json!({
        "id": id, "ink": "teal", "lastWorkAt": null, "name": name, "onlyAccounts": null, "repositories": [],
        "repository": null, "rotateAccounts": false, "running": 0, "slug": name, "tasks": 0,
        "usageLimit": "wait", "working": 0, "worktrees": null, "yours": 0,
    })
}

fn refused(value: Value) -> Failed {
    let error: ApiError = serde_json::from_value(value).expect("an error as the wire has it");
    Failed::of(Box::new(error))
}

/// The tab, open on a draft of its own, with every call it may make answered.
fn tab(host: FakeHost, connections: Vec<Value>) -> (Opened, Rc<NewProjectModel>) {
    tab_on(opened(), None, host, connections)
}

/// The tab on `opened`'s workspace, `away` its name where it is another computer's.
fn tab_on(
    opened: Opened,
    away: Option<&str>,
    host: FakeHost,
    connections: Vec<Value>,
) -> (Opened, Rc<NewProjectModel>) {
    let calls = &opened.calls;
    calls.answer("ListProjects", |_| {
        Ok(json!({ "cursor": 0, "projects": [summary("p1", "halyard")] }))
    });
    calls.answer("GetRepositories", |_| Ok(json!([])));
    calls.answer("ListConnections", move |_| {
        Ok(json!({
            "cursor": 0, "places": [], "connections": connections,
            "products": [
                product("github", "https://github.com", true),
                product("gitlab", "https://gitlab.com", true),
                product("linear", "https://linear.app", false),
            ],
        }))
    });
    calls.answer("ListHostRepositories", |_| {
        let listed = |path: [&str; 2], archived: bool| {
            json!({
                "path": path, "description": null, "private": true, "pushedAt": null,
                "webUrl": format!("https://github.com/{}/{}", path[0], path[1]), "archived": archived,
            })
        };
        Ok(json!([
            listed(["charrette", "althar"], false),
            listed(["you", "tidepool"], false),
            listed(["charrette", "old"], true),
        ]))
    });
    calls.answer("ReadHostReach", |_| Ok(json!({ "limited": null })));
    calls.answer("ListRepositoryOwners", |_| {
        Ok(json!([{ "id": "ada", "name": "ada", "kind": "user" }]))
    });
    calls.answer("ListContainers", |_| {
        Ok(json!([{ "id": "team1", "name": "Northwind", "key": "NOR" }]))
    });
    calls.answer("ReadFolder", |asked| {
        Ok(reading(asked["grant"].as_str().unwrap()))
    });
    calls.answer("PrepareFolder", |asked| {
        Ok(json!({ "did": "started", "path": asked["path"], "branch": "main", "files": 3 }))
    });
    calls.answer("PlaceRepository", |_| {
        Ok(json!({ "name": "northwind-ops", "path": "/Users/me/code/northwind-ops" }))
    });
    calls.answer("MakeRepository", |_| {
        Ok(json!({ "grant": "made", "path": "/Users/me/code/northwind-ops" }))
    });
    calls.answer("CloneRepository", |asked| {
        let name = match &asked["from"]["path"] {
            Value::Array(path) => path.last().unwrap().as_str().unwrap().to_owned(),
            _ => "elsewhere".to_owned(),
        };
        Ok(json!({ "grant": format!("cloned:{name}"), "path": format!("/Users/me/code/{name}") }))
    });
    calls.answer("PublishRepository", |asked| {
        let at = format!(
            "{}/{}",
            asked["owner"]["id"].as_str().unwrap(),
            asked["name"].as_str().unwrap()
        );
        Ok(json!({ "remote": at, "webUrl": format!("https://github.com/{at}"), "branch": "main" }))
    });
    calls.answer("OpenProject", |asked| {
        Ok(summary(asked["projectId"].as_str().unwrap(), "made"))
    });
    calls.accept("SetProjectTracker");
    let model = NewProjectModel::new(opened.workspace.clone(), Rc::new(host), away, &opened.scope);
    settled(&opened, &model);
    (opened, model)
}

/// Everything it reads read, as the page drawn again asks for it.
fn settled(opened: &Opened, model: &NewProjectModel) {
    for _ in 0..4 {
        model.settle();
        opened.runtime.run();
    }
}

fn choose(opened: &Opened, model: &NewProjectModel) {
    model.choose_folders();
    opened.runtime.run();
    settled(opened, model);
}

fn create(opened: &Opened, model: &NewProjectModel) -> Option<ProjectSummary> {
    opened.runtime.finish(model.create())
}

/// What a call was asked, without its command's id.
fn asked(opened: &Opened, tag: &str) -> Vec<Value> {
    let mut made = opened.calls.made_of(tag);
    for one in &mut made {
        one.as_object_mut().unwrap().remove("commandId");
    }
    made
}

/// The calls that make it, in the order they went.
fn order(opened: &Opened) -> Vec<String> {
    let making = [
        "CloneRepository",
        "MakeRepository",
        "PrepareFolder",
        "PublishRepository",
        "OpenProject",
        "SetProjectTracker",
    ];
    opened
        .calls
        .made()
        .into_iter()
        .map(|one| one.tag)
        .filter(|tag| making.contains(&tag.as_str()))
        .collect()
}

fn note(model: &NewProjectModel) -> Option<String> {
    model.shown().setup.foot_note
}

#[test]
fn starts_on_clone_and_starts_git_in_a_folder_with_none_before_the_project_is_made() {
    let (opened, model) = tab(host(&[&["files"]]), vec![]);
    assert_eq!(model.shown().setup.way, Way::Clone);
    model.rename("Tidepool");
    choose(&opened, &model);
    let shown = model.shown();
    assert_eq!(shown.setup.way, Way::Folder);
    assert_eq!(shown.draft.folders[0].place, "~/code/files");
    let here = device().this;
    assert_eq!(
        shown.setup.foot_note.as_deref(),
        Some(format!("Create starts git in it. Its code stays on {here}.").as_str())
    );
    let made = create(&opened, &model).expect("made");
    assert_eq!(made.id, shown.draft.id);
    assert_eq!(
        asked(&opened, "OpenProject"),
        [json!({
            "grant": "files", "name": "Tidepool", "projectId": shown.draft.id,
            "ink": ink_for(&shown.draft.id, &[ProjectInk::Teal]).as_str(),
            "repositories": [{ "grant": "files", "path": "/Users/me/code/files" }],
        })]
    );
    // Nothing connected: nothing put on a host, no tracker set.
    assert_eq!(order(&opened), ["PrepareFolder", "OpenProject"]);
}

#[test]
fn says_an_empty_folder_gets_git_and_one_with_no_commit_gets_its_first() {
    let (opened, model) = tab(host(&[&["empty"], &["unborn"]]), vec![]);
    choose(&opened, &model);
    choose(&opened, &model);
    assert_eq!(
        note(&model).as_deref(),
        Some("Create starts git in it and makes its first commit.")
    );
    assert!(create(&opened, &model).is_none(), "it has no name");
    model.rename("Two");
    assert!(create(&opened, &model).is_some());
    assert_eq!(asked(&opened, "PrepareFolder").len(), 2);
}

#[test]
fn opens_the_project_a_folder_is_already_and_makes_no_second_one() {
    let (opened, model) = tab(host(&[&["halyard"]]), vec![]);
    model.rename("Gateway");
    choose(&opened, &model);
    assert!(create(&opened, &model).is_none());
    let error = model.draft().error.unwrap();
    assert_eq!(error.said, "gateway is halyard already.");
    assert!(matches!(error.fix, Some(DraftFix::Open(project)) if project.id == "p2"));
    assert!(order(&opened).is_empty());
}

#[test]
fn brings_back_a_removed_project_as_it_was() {
    let (opened, model) = tab(host(&[&["kestrel"]]), both());
    opened
        .calls
        .answer("OpenProject", |_| Ok(summary("p-removed", "kestrel")));
    model.rename("Payments");
    choose(&opened, &model);
    let setup = model.shown().setup;
    assert_eq!(setup.back.unwrap().name, "kestrel");
    assert_eq!(setup.home, Home::None);
    assert_eq!(setup.plan, Default::default());
    assert_eq!(create(&opened, &model).unwrap().id, "p-removed");
    assert_eq!(asked(&opened, "OpenProject")[0]["bringBack"], json!(true));
    assert_eq!(
        order(&opened),
        ["OpenProject"],
        "nothing is put on a host, and its tracker is its own"
    );
}

#[test]
fn makes_a_new_project_of_a_removed_ones_folder_beside_another() {
    let (opened, model) = tab(host(&[&["kestrel", "ops"]]), vec![]);
    model.rename("Payments");
    choose(&opened, &model);
    assert_eq!(model.shown().setup.back, None);
    assert!(create(&opened, &model).is_some());
    assert_eq!(asked(&opened, "OpenProject")[0].get("bringBack"), None);
}

#[test]
fn says_why_a_folder_cant_be_had_and_what_puts_it_right() {
    let (opened, model) = tab(host(&[&["inside"], &["locked"]]), vec![]);
    choose(&opened, &model);
    assert_eq!(
        model.draft().error.unwrap().said,
        "That’s a folder inside mono. Add mono itself."
    );
    opened.calls.answer("ReadFolder", |_| {
        Err(refused(json!({
            "_tag": "ApiError", "reason": "FolderRefused", "why": "unreadable", "message": "Althar can’t read it.",
        })))
    });
    choose(&opened, &model);
    assert_eq!(
        model.draft().error.map(|error| error.fix),
        Some(Some(DraftFix::Access))
    );
    // What isn't a folder is said by its name.
    model.drop_in(&[PathBuf::from("/Users/me/notes.txt")]);
    opened.runtime.run();
    assert_eq!(
        model.draft().error.unwrap().said,
        "notes.txt isn’t a folder on this computer."
    );
    assert!(model.draft().reading.is_empty());
}

#[test]
fn changes_a_folder_for_another_and_keeps_it_where_the_picker_is_cancelled() {
    let (opened, model) = tab(host(&[&["local"], &[], &["ops"]]), vec![]);
    choose(&opened, &model);
    let path = "/Users/me/code/tidepool";
    model.replace(path);
    settled(&opened, &model);
    assert_eq!(model.draft().folders[0].path, path);
    model.replace(path);
    settled(&opened, &model);
    let folders = model.draft().folders;
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].name, "ops");
    model.leave_out(&folders[0].path);
    assert!(model.draft().folders.is_empty());
}

#[test]
fn offers_what_is_named_like_it_and_says_which_project_one_is_in() {
    let (opened, model) = tab(host(&[]), vec![]);
    opened.calls.answer("GetRepositories", |_| {
        Ok(json!([{
            "id": "r1", "name": "app", "path": "/Users/me/code/northwind/app", "branch": "main", "folder": null,
            "fork": null, "host": null, "role": "primary", "setup": null, "tasks": 0,
        }]))
    });
    model.on_way(Way::Folder);
    settled(&opened, &model);
    let all = model.shown().found.unwrap();
    assert_eq!((all.like, all.first.len()), (None, 2));
    model.rename("Tidepool");
    let like = model.shown().found.unwrap();
    assert_eq!(like.like.as_deref(), Some("Tidepool"));
    assert_eq!(like.first[0].name, "tidepool-old");
    assert_eq!(like.more[0].name, "app");
    model.add("f-app");
    // Shown as being read at once, and offered no more.
    assert_eq!(model.draft().reading[0].name.as_deref(), Some("app"));
    settled(&opened, &model);
    let shown = model.shown();
    assert!(shown.found.unwrap().more.is_empty());
    assert_eq!(shown.draft.folders[0].place, "~/code/northwind/app");
    assert!(matches!(
        &shown.findings[..],
        [Finding::Unconnected { remote, changes, .. }] if remote == "northwind-co/app" && *changes == "pull requests"
    ));
}

#[test]
fn offers_nothing_where_the_look_failed() {
    let nowhere = FakeHost {
        found: None,
        ..FakeHost::default()
    };
    let (_opened, model) = tab(nowhere, vec![]);
    model.on_way(Way::Folder);
    assert_eq!(model.shown().found, Some(Default::default()));
}

#[test]
fn puts_a_repository_only_here_on_github_before_the_project_is_made() {
    let (opened, model) = tab(host(&[&["local"]]), both());
    model.rename("Tide Pool");
    choose(&opened, &model);
    let setup = model.shown().setup;
    let Home::Picks(home) = &setup.home else {
        panic!("a repository only here is put somewhere: {:?}", setup.home);
    };
    assert_eq!(home.chosen.as_deref(), Some("conn1"));
    assert_eq!(home.name, "tide-pool");
    assert_eq!(
        setup.foot_note.as_deref(),
        Some("Create puts it on GitHub.")
    );
    assert!(create(&opened, &model).is_some());
    assert_eq!(
        asked(&opened, "PublishRepository"),
        [json!({
            "at": { "grant": "local", "path": "/Users/me/code/tidepool" }, "connectionId": "conn1",
            "owner": { "id": "ada", "name": "ada", "kind": "user" }, "name": "tide-pool", "private": true,
        })]
    );
    assert_eq!(
        asked(&opened, "SetProjectTracker")[0]["tracker"],
        json!({ "connectionId": "lin1", "container": { "id": "team1", "name": "Northwind" } })
    );
    assert_eq!(
        order(&opened),
        ["PublishRepository", "OpenProject", "SetProjectTracker"]
    );
}

#[test]
fn says_a_name_taken_at_the_name_and_starts_git_once() {
    let (opened, model) = tab(host(&[&["files"]]), both());
    let taken = Rc::new(Cell::new(true));
    let first = taken.clone();
    opened.calls.answer("PublishRepository", move |asked| {
        if first.replace(false) {
            return Err(refused(json!({
                "_tag": "ApiError", "reason": "PublishRefused", "why": "taken", "message": "There’s one already.",
            })));
        }
        assert_eq!(asked["name"], "tidepool-2");
        Ok(json!({ "remote": "ada/tidepool-2", "webUrl": "https://github.com/ada/tidepool-2", "branch": "main" }))
    });
    model.rename("Tidepool");
    choose(&opened, &model);
    assert!(create(&opened, &model).is_none());
    let draft = model.draft();
    assert_eq!(draft.home_error.as_deref(), Some("There’s one already."));
    assert!(!draft.creating && draft.error.is_none());
    model.on_repository_name("tidepool-2");
    assert_eq!(model.draft().home_error, None);
    assert!(create(&opened, &model).is_some());
    assert_eq!(asked(&opened, "PrepareFolder").len(), 1);
}

#[test]
fn asks_for_a_name_on_the_host_or_stays_only_here() {
    let (opened, model) = tab(host(&[&["local"]]), both());
    model.rename("Tidepool");
    choose(&opened, &model);
    model.on_repository_name("");
    assert!(create(&opened, &model).is_none());
    assert_eq!(model.draft().home_error.as_deref(), Some("Give it a name."));
    assert!(order(&opened).is_empty());
    model.on_home(None);
    model.on_issues(DraftIssues::None);
    assert_eq!(note(&model), None);
    assert!(create(&opened, &model).is_some());
    assert_eq!(order(&opened), ["OpenProject"]);
}

#[test]
fn waits_for_where_it_can_go_or_says_it_couldnt_be_read() {
    let (opened, model) = tab(host(&[&["local"]]), both());
    model.rename("Tidepool");
    opened.calls.hold("ListRepositoryOwners");
    choose(&opened, &model);
    let making = model.create();
    assert_eq!(
        note(&model).as_deref(),
        Some("Reading where it can go…"),
        "said before anything has answered"
    );
    assert!(opened.calls.let_go("ListRepositoryOwners"));
    assert!(opened.runtime.finish(making).is_some());
    assert_eq!(
        asked(&opened, "PublishRepository")[0]["owner"]["id"],
        json!("ada")
    );

    let (opened, model) = tab(host(&[&["local"]]), both());
    opened.calls.answer("ListRepositoryOwners", |_| {
        Err(refused(
            json!({ "_tag": "ApiError", "reason": "HostFailed", "message": "offline" }),
        ))
    });
    model.rename("Tidepool");
    choose(&opened, &model);
    assert!(create(&opened, &model).is_none());
    assert_eq!(
        model.draft().home_error.as_deref(),
        Some("Where it can go couldn’t be read. Try again.")
    );
    assert!(order(&opened).is_empty());
}

#[test]
fn clones_the_one_chosen_where_code_is_kept() {
    let (opened, model) = tab(host(&[]), both());
    model.choose_clone("conn1:you/tidepool");
    settled(&opened, &model);
    let shown = model.shown();
    assert_eq!(
        shown.draft.name, "Tidepool",
        "named after it, where it had no name"
    );
    assert_eq!(shown.usual.unwrap().place, "~/code");
    assert!(matches!(
        shown.setup.home,
        Home::Fixed { said, .. } if said == "On GitHub, at you/tidepool. Tasks open pull requests there."
    ));
    assert_eq!(
        shown.setup.foot_note.as_deref(),
        Some("Create clones you/tidepool.")
    );
    // Linear is connected, so its issues go there unless the person says.
    assert!(matches!(
        shown.setup.issues.chosen,
        DraftIssues::Tracker { .. }
    ));
    model.on_issues(DraftIssues::Host);
    let made = create(&opened, &model).unwrap();
    assert_eq!(
        asked(&opened, "CloneRepository"),
        [
            json!({ "grant": "code", "from": { "connectionId": "conn1", "path": ["you", "tidepool"] } })
        ]
    );
    assert_eq!(
        asked(&opened, "SetProjectTracker"),
        [json!({
            "projectId": made.id,
            "tracker": { "connectionId": "conn1", "container": { "id": "you/tidepool", "name": "you/tidepool" } },
        })]
    );
    assert_eq!(
        order(&opened),
        [
            "CloneRepository",
            "PrepareFolder",
            "OpenProject",
            "SetProjectTracker"
        ]
    );
}

#[test]
fn adds_the_one_here_only_where_it_is_the_same_repository() {
    for (remote, clones) in [
        ("git@gitlab.com:you/tidepool.git", 1),
        ("git@github.com:You/Tidepool.git", 0),
    ] {
        let mut here = host(&[]);
        here.found = Some(FoundRepositories {
            looked_in: vec!["~/code".into()],
            repositories: vec![found("f-tidepool", "tidepool", "~/code/tidepool")],
        });
        let (opened, model) = tab(here, both());
        opened.calls.answer("ReadFolder", move |_| {
            Ok(json!({
                "kind": "repository", "name": "tidepool", "project": null,
                "repositories": [repo("/Users/me/code/tidepool", Some(remote))],
            }))
        });
        model.choose_clone("conn1:you/tidepool");
        assert!(create(&opened, &model).is_some());
        assert_eq!(asked(&opened, "CloneRepository").len(), clones, "{remote}");
    }
}

#[test]
fn clones_and_makes_once_however_often_create_is_pressed() {
    let once = |opened: &Opened| {
        let refuses = Cell::new(true);
        opened.calls.answer("OpenProject", move |asked| {
            if refuses.replace(false) {
                return Err(refused(
                    json!({ "_tag": "ApiError", "reason": "GitFailed", "message": "Git couldn’t read it." }),
                ));
            }
            Ok(summary(asked["projectId"].as_str().unwrap(), "made"))
        });
    };
    let (opened, model) = tab(host(&[]), both());
    once(&opened);
    model.choose_clone("conn1:you/tidepool");
    assert!(create(&opened, &model).is_none());
    assert_eq!(model.draft().error.unwrap().said, "Git couldn’t read it.");
    assert!(create(&opened, &model).is_some());
    assert_eq!(asked(&opened, "CloneRepository").len(), 1);

    let (opened, model) = tab(host(&[]), vec![]);
    once(&opened);
    model.on_way(Way::New);
    model.start_fresh();
    assert!(
        model.draft().reading.is_empty(),
        "it is named after the project, which has no name"
    );
    model.rename("Northwind Ops");
    model.start_fresh();
    settled(&opened, &model);
    assert_eq!(model.draft().fresh.unwrap().place, "~/code/northwind-ops");
    assert!(create(&opened, &model).is_none());
    assert!(create(&opened, &model).is_some());
    assert_eq!(asked(&opened, "MakeRepository").len(), 1);
}

#[test]
fn makes_nothing_where_the_person_cancels_where_it_goes() {
    let nowhere = FakeHost {
        clone_place: None,
        ..host(&[])
    };
    let (opened, model) = tab(nowhere, both());
    model.choose_clone("conn1:you/tidepool");
    assert_eq!(model.shown().usual, None);
    assert!(create(&opened, &model).is_none());
    let draft = model.draft();
    assert!(!draft.creating && draft.error.is_none());
    assert!(order(&opened).is_empty());
}

#[test]
fn says_a_single_sign_on_stops_it_with_where_to_sign_in() {
    let (opened, model) = tab(host(&[]), both());
    opened.calls.answer("CloneRepository", |_| {
        Err(refused(json!({
            "_tag": "ApiError", "reason": "CloneRefused", "why": "sso",
            "detail": "https://github.com/orgs/charrette/sso", "message": "Sign in first.",
        })))
    });
    model.choose_clone("conn1:charrette/althar");
    assert!(create(&opened, &model).is_none());
    assert_eq!(
        model.draft().error.unwrap().fix,
        Some(DraftFix::Sso(Some(
            "https://github.com/orgs/charrette/sso".into()
        )))
    );
}

#[test]
fn clones_a_url_pasted_with_the_persons_own_git() {
    let (opened, model) = tab(host(&[]), both());
    let url = "https://gitlab.com/someone/elsewhere.git";
    model.on_query(url);
    let pasted = model.shown().hosts.pasted.unwrap();
    model.choose_clone(&pasted.id);
    assert!(create(&opened, &model).is_some());
    assert_eq!(
        asked(&opened, "CloneRepository"),
        [json!({ "grant": "code", "from": { "url": url } })]
    );
}

#[test]
fn clones_several_and_leaves_out_one_pressed_again() {
    let (opened, model) = tab(host(&[]), both());
    model.rename("Tidepool");
    model.choose_clone("conn1:you/tidepool");
    model.choose_clone("conn1:charrette/althar");
    assert_eq!(
        note(&model).as_deref(),
        Some("Create clones you/tidepool and charrette/althar.")
    );
    model.choose_clone("conn1:charrette/althar");
    assert_eq!(note(&model).as_deref(), Some("Create clones you/tidepool."));
    model.choose_clone("conn1:charrette/althar");
    assert!(create(&opened, &model).is_some());
    assert_eq!(asked(&opened, "CloneRepository").len(), 2);
    assert_eq!(
        asked(&opened, "OpenProject")[0]["repositories"],
        json!([
            { "grant": "cloned:tidepool", "path": "/Users/me/code/tidepool" },
            { "grant": "cloned:althar", "path": "/Users/me/code/althar" },
        ])
    );
}

#[test]
fn opens_nothing_when_its_tab_closed_while_it_was_made() {
    let (opened, model) = tab(host(&[&["ops"]]), vec![]);
    model.rename("Northwind");
    choose(&opened, &model);
    opened.calls.hold("OpenProject");
    let making = model.create();
    assert!(model.draft().creating);
    model.close();
    // Held until it is asked: the call goes as the work runs.
    let made = Rc::new(Cell::new(None));
    let telling = made.clone();
    opened
        .scope
        .detach(async move { telling.set(Some(making.await.is_some())) });
    opened.runtime.run();
    assert!(opened.calls.let_go("OpenProject"));
    opened.runtime.run();
    assert_eq!(made.take(), Some(false));
}

#[test]
fn waits_for_a_folder_still_being_read() {
    let (opened, model) = tab(host(&[]), vec![]);
    model.rename("Northwind");
    model.drop_in(&[PathBuf::from("/Users/me/ops")]);
    assert_eq!(model.draft().reading.len(), 1);
    let making = model.create();
    settled(&opened, &model);
    assert!(opened.runtime.finish(making).is_none());
    assert!(
        order(&opened).is_empty(),
        "pressed too soon, it makes nothing"
    );
    assert!(create(&opened, &model).is_some());
}

#[test]
fn on_another_computers_workspace_is_made_of_what_is_found_there_and_never_of_this_computers() {
    // What this computer would say, were it asked.
    let host = FakeHost {
        found: Some(FoundRepositories {
            looked_in: vec!["~/code".into()],
            repositories: vec![FoundRepository {
                id: "f-app".into(),
                name: "app".into(),
                place: "~/code/northwind/app".into(),
                branch: None,
                worked: 0,
            }],
        }),
        clone_place: Some(ClonePlace {
            grant: "mine".into(),
            place: "~/code".into(),
        }),
        ..FakeHost::default()
    };
    let there = opened_as("home_studio", FakeWorkspace::new());
    there.calls.answer("FindWorkspaceFolders", |_| {
        Ok(json!({
            "lookedIn": ["~"], "place": { "grant": "there", "where": "/srv/code" },
            "repositories": [{ "grant": "local", "name": "tidepool", "where": "~/tidepool", "branch": "main", "worked": 0 }],
        }))
    });
    let (opened, model) = tab_on(there, Some("studio"), host, Vec::new());
    assert_eq!(model.place().name, "studio");
    assert!(!model.older());
    // Where a clone goes is the workspace's to say.
    assert_eq!(
        model.shown().usual.map(|place| place.place).as_deref(),
        Some("/srv/code")
    );

    model.on_way(Way::Folder);
    let found = model.there();
    let names: Vec<String> = (found.repositories.unwrap().into_iter())
        .map(|one| one.name)
        .collect();
    assert_eq!(names, ["tidepool"]);
    // Its list is the way in itself: nothing of this computer's is offered beside it.
    assert_eq!(model.shown().found, None);

    model.pick("local");
    assert_eq!(model.there().picked, ["local"], "at once");
    settled(&opened, &model);
    assert_eq!(asked(&opened, "ReadFolder"), [json!({ "grant": "local" })]);
    assert_eq!(model.draft().folders.len(), 1);
    model.pick("local");
    assert!(model.there().picked.is_empty());
    assert!(model.draft().folders.is_empty());

    // A new repository goes to the place there, no picker asked.
    model.on_way(Way::New);
    model.rename("Northwind ops");
    model.start_fresh();
    settled(&opened, &model);
    assert_eq!(asked(&opened, "PlaceRepository")[0]["grant"], "there");
}

#[test]
fn an_address_pasted_on_the_welcome_is_chosen_to_clone_and_names_the_project_once() {
    let there = opened_as("home_studio", FakeWorkspace::new());
    there.calls.answer("FindWorkspaceFolders", |_| {
        Ok(json!({ "lookedIn": [], "place": { "grant": "there", "where": "/srv/code" }, "repositories": [] }))
    });
    let (opened, model) = tab_on(there, Some("studio"), FakeHost::default(), Vec::new());
    model.clone_pasted("https://github.com/charrette/althar.git");
    settled(&opened, &model);
    let draft = model.draft();
    assert_eq!(
        (draft.way, draft.clones.len(), draft.name.as_str()),
        (Some(Way::Clone), 1, "Althar")
    );
    // Pasted again on the same draft, it stays chosen.
    model.clone_pasted("https://github.com/charrette/althar.git");
    assert_eq!(model.draft().clones.len(), 1);
}

#[test]
fn on_another_computers_workspace_this_computers_projects_on_a_host_are_offered_to_clone() {
    let here = |id: &str, name: &str, remotes: Value| {
        serde_json::from_value(json!({
            "id": id, "name": name, "ink": "clay", "working": 0, "yours": 0, "remotes": remotes,
        }))
        .unwrap()
    };
    let host = || FakeHost {
        projects_here: vec![
            here(
                "p1",
                "Site",
                json!([{ "url": "https://github.com/acme/site", "product": "github", "host": "github.com", "path": "acme/site" }]),
            ),
            here("p2", "Only here", json!([])),
        ],
        ..FakeHost::default()
    };
    let offered = |model: &NewProjectModel| {
        model.on_way(Way::Clone);
        let listed = model.shown().hosts.repositories.unwrap_or_default();
        (listed.into_iter().map(|one| one.id))
            .filter(|id| id.starts_with("here:"))
            .collect::<Vec<_>>()
    };
    let there = opened_as("home_studio", FakeWorkspace::new());
    there.calls.answer("FindWorkspaceFolders", |_| {
        Ok(json!({ "lookedIn": [], "place": { "grant": "there", "where": "/srv/code" }, "repositories": [] }))
    });
    let (opened, model) = tab_on(there, Some("studio"), host(), Vec::new());
    assert_eq!(offered(&model), ["here:https://github.com/acme/site"]);
    // Cloned there by its page, as the workspace isn't connected to the host.
    model.rename("Site");
    model.choose_clone("here:https://github.com/acme/site");
    settled(&opened, &model);
    assert!(create(&opened, &model).is_some());
    assert_eq!(
        asked(&opened, "CloneRepository")[0]["from"]["url"],
        "https://github.com/acme/site"
    );

    // No tracker is offered to connect for another computer's workspace.
    assert!(model.shown().setup.issues.away.is_empty());

    // This computer's own window has them already, and offers its trackers.
    let (_opened, model) = tab(host(), Vec::new());
    assert!(offered(&model).is_empty());
    assert!(!model.shown().setup.issues.away.is_empty());
}
