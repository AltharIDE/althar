//! `setup/SkillTiles`: its stories' `Kept`, the section with a model behind it (switches and removals change what
//! shows), each opened skill a `SkillSheet`, and Add from GitHub opening the `AddSkillDialog`.

use std::rc::Rc;

use althar_kit_setup::{
    SkillReviewModel, SkillsFound,
    tool_tiles::{
        AddSkillDialog, SkillSheet, SkillTileModel, SkillTiles, TOOL_ROLES, ToolAgentView,
        ToolHereState, ToolProjectView, ToolSyncModel,
    },
};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement as _, SharedString, Window, div,
};
use serde_json::json;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.local("src/setup/ToolTiles/SkillTiles.stories.tsx", "Kept", kept);
}

type Skills = Entity<Vec<SkillTileModel>>;
/// The way back from a tile's sheet.
type Back = Rc<dyn Fn(&mut Window, &mut App)>;

/// Changes one skill of the model.
fn change(skills: &Skills, id: &str, cx: &mut App, to: impl FnOnce(&mut SkillTileModel)) {
    skills.update(cx, |skills, cx| {
        if let Some(one) = skills.iter_mut().find(|one| one.id.as_ref() == id) {
            to(one);
        }
        cx.notify();
    });
}

const SHA: &str = "3f9c2b17a0d84e6c9b1f5a2e7d3c8b4a6f0e1d2c";

/// The story's `CARD`: the one read before it is added.
fn card() -> SkillReviewModel {
    serde_json::from_value(json!({
        "id": "release-notes",
        "repo": "charrette/agent-skills",
        "ref": "main",
        "sha": SHA,
        "subpath": "skills/release-notes",
        "license": "MIT",
        "description": "Write the notes for a release from the pull requests merged since the last tag.",
        "instructions": "---\nname: release-notes\ndescription: Write the notes for a release.\n---\n\n# Release notes\n",
        "files": [{ "path": "SKILL.md", "bytes": 1840, "executable": false }],
        "findings": [],
        "installable": true,
        "replaces": null,
        "update": false,
        "changes": [{ "path": "SKILL.md", "change": "added", "lines": [{ "kind": "added", "text": "# Release notes" }] }],
    }))
    .expect("the card reads as a SkillReviewModel")
}

/// What the dialog shows: the folders found, or the review of one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Adding {
    Find,
    Review,
}

/// `Kept`: the section with a model behind it.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let agents: Vec<ToolAgentView> = props.get("agents").unwrap_or_default();
    let projects: Vec<ToolProjectView> = props.get("projects").unwrap_or_default();
    let given: Vec<SkillTileModel> = props.get("skills").unwrap_or_default();
    let given_sync: ToolSyncModel = props.get("sync").expect("a SkillTiles is given its sync");
    let skills: Skills = window.use_keyed_state((id.clone(), "skills"), cx, |_, _| given);
    let sync = window.use_keyed_state((id.clone(), "sync"), cx, |_, _| given_sync);
    let adding = window.use_keyed_state((id.clone(), "adding"), cx, |_, _| None::<Adding>);
    let (now_skills, now_sync, now_adding) = (
        skills.read(cx).clone(),
        sync.read(cx).clone(),
        *adding.read(cx),
    );

    let sheet = {
        let (skills, agents, projects, id) =
            (skills.clone(), agents.clone(), projects.clone(), id.clone());
        move |skill: &SkillTileModel, back: Back| {
            let key: SharedString = skill.id.clone();
            let (on_roles, on_project, on_update, on_remove) = (
                skills.clone(),
                skills.clone(),
                skills.clone(),
                skills.clone(),
            );
            let keys = (key.clone(), key.clone(), key.clone(), key.clone());
            SkillSheet::new(
                (id.clone(), "sheet"),
                skill.clone(),
                agents.clone(),
                projects.clone(),
                move |window, cx| back(window, cx),
            )
            .on_roles(move |roles, _, cx| {
                change(&on_roles, &keys.0, cx, |one| one.roles = roles);
            })
            .on_project(move |project, on, _, cx| {
                change(&on_project, &keys.1, cx, |one| {
                    one.off_in.retain(|id| id != project);
                    if !on {
                        one.off_in.push(project.clone());
                    }
                });
            })
            .on_update(move |_, cx| {
                change(&on_update, &keys.2, cx, |one| one.update = false);
            })
            .on_remove(move |_, cx| {
                let key = keys.3.clone();
                on_remove.update(cx, |skills, cx| {
                    skills.retain(|one| one.id != key);
                    cx.notify();
                });
            })
            .into_any_element()
        }
    };

    let mut tiles = SkillTiles::new(
        (id.clone(), "tiles"),
        now_skills,
        agents,
        projects,
        now_sync,
    )
    .loading(props.bool("loading"))
    .error(props.get::<SharedString>("error"))
    .default_open(props.get::<SharedString>("defaultOpen"))
    .sheet(sheet);
    if let Some(on) = props.handler("onRetry") {
        tiles = tiles.on_retry(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenChange") {
        tiles = tiles.on_open_change(move |open, _, _| on.call(open.map(|id| id.to_string())));
    }
    {
        let (on, skills) = (props.handler("onRoles"), skills.clone());
        tiles = tiles.on_roles(move |skill, roles, _, cx| {
            if let Some(on) = &on {
                on.call((
                    skill.name.to_string(),
                    roles.iter().map(|role| role.name()).collect::<Vec<_>>(),
                ));
            }
            change(&skills, &skill.id, cx, |one| one.roles = roles);
        });
    }
    {
        let (on, sync) = (props.handler("onSync"), sync.clone());
        tiles = tiles.on_sync(move |on_now, take_back, _, cx| {
            if let Some(on) = &on {
                on.call((on_now, take_back));
            }
            sync.update(cx, |sync, cx| {
                sync.on = on_now;
                cx.notify();
            });
        });
    }
    {
        let (on, adding) = (props.handler("onAdd"), adding.clone());
        tiles = tiles.on_add(move |_, cx| {
            if let Some(on) = &on {
                on.call(());
            }
            adding.update(cx, |adding, cx| {
                *adding = Some(Adding::Find);
                cx.notify();
            });
        });
    }

    let dialog = now_adding.map(|step| {
        let set = {
            let adding = adding.clone();
            move |to: Option<Adding>, cx: &mut App| {
                adding.update(cx, |adding, cx| {
                    *adding = to;
                    cx.notify();
                })
            }
        };
        let (close, review, back, install) = (set.clone(), set.clone(), set.clone(), set.clone());
        let add_to = skills.clone();
        AddSkillDialog::new((id.clone(), "add"), move |_, cx| close(None, cx))
            .found(Some(SkillsFound {
                repo: "charrette/agent-skills".into(),
                sha: SHA.into(),
                paths: vec!["skills/release-notes".into(), "skills/changelog".into()],
            }))
            .card((step == Adding::Review).then(card))
            .on_find(|_, _, _| {})
            .on_review(move |_, _, cx| review(Some(Adding::Review), cx))
            .on_back(move |_, cx| back(Some(Adding::Find), cx))
            .on_install(move |_, _, cx| {
                let added = SkillTileModel {
                    id: "release-notes".into(),
                    name: "release-notes".into(),
                    about: card().description.unwrap_or_default(),
                    roles: TOOL_ROLES.to_vec(),
                    off_in: Vec::new(),
                    repository: None,
                    here: ["claude", "codex", "opencode"]
                        .into_iter()
                        .map(|agent| (SharedString::from(agent), ToolHereState::Added))
                        .collect(),
                    home: Some("~/.agents/skills/release-notes".into()),
                    from: Some("charrette/agent-skills".into()),
                    update: false,
                    failed: None,
                };
                add_to.update(cx, |skills, cx| {
                    skills.retain(|one| one.id.as_ref() != "release-notes");
                    skills.push(added);
                    cx.notify();
                });
                install(None, cx);
            })
    });
    match dialog {
        None => tiles.into_any_element(),
        Some(dialog) => div().child(tiles).child(dialog).into_any_element(),
    }
}
