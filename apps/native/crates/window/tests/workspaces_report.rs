//! Where this computer's projects are on their code hosts, as its window tells the others (`WorkspaceReport.tsx`): told
//! as each is read, with nothing drawn between.

mod support;

use std::cell::Cell;
use std::rc::Rc;

use althar_contract::ProjectSummary;
use althar_window::features::workspaces::report::Places;
use serde_json::json;
use support::opened;

fn project(id: &str) -> ProjectSummary {
    serde_json::from_value(json!({
        "id": id, "name": id, "slug": id, "ink": "teal", "lastWorkAt": "2026-10-05T09:00:00.000Z",
        "repository": "/code/kestrel", "repositories": ["kestrel"], "worktrees": "/w", "tasks": 1,
        "running": 0, "yours": 0, "working": 0, "usageLimit": "move", "rotateAccounts": true,
        "onlyAccounts": null, "coordinatorThreadId": format!("{id}-thread"),
    }))
    .expect("a project")
}

#[test]
fn says_that_a_projects_code_was_found_once_it_is_read() {
    let opened = opened();
    opened.calls.answer("GetRepositories", |asked| {
        let id = asked["projectId"].as_str().unwrap_or_default();
        Ok(
            json!([{ "id": "repo_1", "name": id, "role": "service", "tasks": 0, "host": {
                "name": "GitHub", "path": format!("acme/{id}"), "product": "github", "url": format!("https://github.com/acme/{id}"),
            } }]),
        )
    });
    opened.calls.hold("GetRepositories");
    let told = Rc::new(Cell::new(0));
    let counting = told.clone();
    let mut places = Places::default();
    let mut follow = |projects: &[ProjectSummary]| {
        let counting = counting.clone();
        places.follow(projects, opened.workspace.reads(), move || {
            counting.set(counting.get() + 1)
        });
        let paths = |id| places.of(id).into_iter().map(|one| one.path);
        projects
            .iter()
            .flat_map(|one| paths(&one.id))
            .collect::<Vec<_>>()
    };
    let (kestrel, heron) = (project("kestrel"), project("heron"));
    let both = [kestrel.clone(), heron];
    assert!(follow(&both).is_empty(), "not read yet");
    opened.runtime.run();
    let before = told.get();
    assert!(opened.calls.let_go("GetRepositories"));
    opened.runtime.run();
    assert!(told.get() > before, "told as the first is read");
    assert_eq!(follow(&both).len(), 1);
    assert!(opened.calls.let_go("GetRepositories"));
    opened.runtime.run();
    assert_eq!(follow(&both), ["acme/kestrel", "acme/heron"]);
    // Followed again, each is read once; a project gone is let go of.
    assert_eq!(follow(&[kestrel]), ["acme/kestrel"]);
    assert_eq!(opened.calls.made_of("GetRepositories").len(), 2);
}
