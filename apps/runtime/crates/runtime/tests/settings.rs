//! An agent's card asking to turn skills on, answered: Althar's store of skills changes only as the card said it would, and
//! goes back where the record of it isn't kept.

#![cfg(unix)]

mod support;

use std::path::Path;

use serde_json::{Value, json};
use support::{Window, profile, start, store};

const AT: &str = "2026-11-01T10:00:00.000Z";

/// Each by the hash of its files.
const SKILLS: [(&str, &str); 2] = [
    (
        "alpha",
        "763e14046a005b6c8432582e2b7d291cf35092ca6cc48a774ab73af39a3b3f3b",
    ),
    (
        "beta",
        "ebff9541ab66149f590d5afe0a7da37095b61e0ddb4868ff122cb8f5231bbd1d",
    ),
];

fn ones(kind: &str) -> String {
    format!("{kind}_{}", "1".repeat(32))
}

/// Althar's own store, with these two of the person's, each on or off.
fn installed(profile: &Path, on: [bool; 2]) {
    let skills = profile.join("skills");
    let mut installs = Vec::new();
    for ((id, hash), active) in SKILLS.iter().zip(on) {
        let object = skills.join("objects").join(hash);
        std::fs::create_dir_all(&object).unwrap();
        let text = format!("---\nname: {id}\ndescription: Use when testing {id}.\n---\nDo {id}.\n");
        std::fs::write(object.join("SKILL.md"), text).unwrap();
        installs.push(json!({
            "id": id, "source": "local", "treeHash": hash, "review": "reviewed", "active": active,
        }));
    }
    let kept = json!({ "version": 1, "installs": installs }).to_string();
    std::fs::write(skills.join("installs.json"), kept).unwrap();
}

/// Which of the two are on.
fn on(profile: &Path) -> [bool; 2] {
    let kept = std::fs::read(profile.join("skills/installs.json")).unwrap();
    let kept: Value = serde_json::from_slice(&kept).unwrap();
    SKILLS.map(|(id, _)| {
        let installs = kept["installs"].as_array().unwrap();
        installs.iter().find(|one| one["id"] == id).unwrap()["active"] == true
    })
}

/// The coordinator's card saying it turns beta on, asked for in a change that named alpha too, off as it was.
fn asked(profile: &Path) {
    let moves = json!([{
        "key": "skills", "label": "Skills on", "before": "beta: off", "after": "beta: on", "changes": ["Skills on › beta: off → on"],
        "widens": true,
    }]);
    let content = json!({
        "changeId": null, "section": "althar/skills", "title": "Skills", "project": null, "moves": moves,
        "by": { "kind": "coordinator", "taskId": null, "title": null }, "loosens": true, "words": null, "why": null,
        "state": "asked", "said": null,
    });
    let rows = format!(
        r#"INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{project}', 'shop', 'Shop', '{act}', '{AT}');
           INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('{thread}', '{project}', 'coordinator', '{act}', '{AT}');
           INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at)
             VALUES ('{item}', '{project}', '{thread}', 1, 'setting', '{content}', '{AT}');
           INSERT INTO setting_changes (id, project_id, section, change, before, after, by_kind, thread_id, item_id, loosens, state, created_at, updated_at)
             VALUES ('item_{twos}', NULL, 'althar/skills', '{{"skills":{{"alpha":false,"beta":true}}}}', '{{"skills":{{"beta":false}}}}',
               '{{"skills":{{"beta":true}}}}', 'coordinator', '{thread}', '{item}', 1, 'asked', '{AT}', '{AT}');"#,
        project = ones("proj"),
        act = ones("act"),
        thread = ones("thr"),
        item = ones("item"),
        twos = "2".repeat(32),
    );
    store(profile).execute_batch(&rows).unwrap();
}

fn state(profile: &Path) -> String {
    let store = store(profile);
    let state = "SELECT state FROM setting_changes";
    store.query_row(state, [], |row| row.get(0)).unwrap()
}

fn yes(app: &mut Window) -> Result<Value, Value> {
    let answer = json!({ "itemId": ones("item"), "yes": true });
    app.call("AnswerSettingChange", answer)
}

#[test]
fn a_yes_turns_on_what_the_card_said_or_nothing() {
    let profile = profile();
    let root = profile.path();
    asked(root);
    // The person turned alpha on since: the change named it too, and the card doesn't say so.
    installed(root, [true, false]);
    let mut app = start(root);
    app.ready();
    let mut app = Window::open(app);
    yes(&mut app).unwrap();
    assert_eq!((on(root), state(root).as_str()), ([true, false], "moot"));
    // Off as it was, beta alone is turned on.
    installed(root, [false, false]);
    let again = "UPDATE setting_changes SET state = 'asked'";
    store(root).execute_batch(again).unwrap();
    yes(&mut app).unwrap();
    assert_eq!((on(root), state(root).as_str()), ([false, true], "done"));
    app.stop();
}

#[test]
fn a_yes_whose_record_isnt_kept_leaves_the_skills_as_they_were() {
    let profile = profile();
    let root = profile.path();
    asked(root);
    installed(root, [false, false]);
    let mut app = start(root);
    app.ready();
    let mut app = Window::open(app);
    let refuses = "CREATE TRIGGER full BEFORE UPDATE ON setting_changes BEGIN SELECT RAISE(ABORT, 'full'); END";
    store(root).execute_batch(refuses).unwrap();
    yes(&mut app).unwrap_err();
    assert_eq!((on(root), state(root).as_str()), ([false, false], "asked"));
    store(root).execute_batch("DROP TRIGGER full").unwrap();
    yes(&mut app).unwrap();
    assert_eq!((on(root), state(root).as_str()), ([false, true], "done"));
    app.stop();
}
