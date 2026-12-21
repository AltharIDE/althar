//! The models every agent offers (`shared/models/models.ts`, tests/renderer/shared/models/models.test.tsx): one list,
//! each known by its agent and its own id, named as people know them; a running thread moved to a choice; the person's
//! pins; a worker's models.
//!
//! The hooks' cases (`reading the models`, `naming a model on a screen`) are `models_model_names.rs` and
//! `data_models.rs`.

mod models_fixtures;
mod support;

use althar_client::Calls;
use althar_contract::{AgentModels, AgentStatus, ProjectWorker};
use althar_window::shared::models::catalog::{
    Brand, Catalog, Keeping, ModelPrefs, StuckStep, catalog_of, default_effort_of, default_pins,
    effort_id, effort_name, info_of, maker_of, model_name, move_to, on_worker, start_effort_of,
    toggle_pin,
};
use althar_window::shared::models::choice::choice_of;
use althar_window::shared::models::{Choice, key_of};
use althar_window::shared::words::device;
use althar_window::state::Saved;
use serde_json::{Value, json};

use models_fixtures::*;
use support::opened;

fn catalog() -> Catalog {
    catalog_of(&models(), &signed_in(), Keeping::default())
}

fn named<'a>(
    catalog: &'a Catalog,
    id: &str,
) -> &'a althar_window::shared::models::catalog::ModelInfo {
    catalog.models.iter().find(|info| info.id == id).unwrap()
}

#[test]
fn are_one_list_each_known_by_its_agent_and_its_own_id() {
    let catalog = catalog();
    let listed: Vec<(&str, &str, &str)> = catalog
        .models
        .iter()
        .map(|info| (info.id.as_str(), info.name.as_str(), info.short.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            (
                "claude-code:default",
                "Claude Code default",
                "Claude Code default"
            ),
            ("claude-code:opus", "Claude Opus", "Claude Opus"),
            ("claude-code:sonnet", "Claude Sonnet", "Claude Sonnet"),
            ("codex:gpt-5.2-codex", "gpt-5.2-codex", "gpt-5.2-codex"),
            ("codex:gpt-5.2", "gpt-5.2", "gpt-5.2"),
        ]
    );
    let sonnet = &catalog.models[2];
    assert_eq!(sonnet.mark, Some(Brand::Anthropic));
    assert_eq!(sonnet.efforts, ["Low", "Medium", "High"]);
    assert_eq!(sonnet.note.as_deref(), Some("For everyday tasks"));
    assert_eq!(sonnet.via.as_deref(), Some("via Claude Code"));
    assert_eq!(catalog.runtimes.len(), 2);
    assert_eq!(
        (
            catalog.runtimes[0].id.as_str(),
            catalog.runtimes[0].how.clone(),
            catalog.runtimes[0].brand
        ),
        ("claude-code", None, Some(Brand::ClaudeCode))
    );
    assert_eq!(
        (
            catalog.runtimes[1].id.as_str(),
            catalog.runtimes[1].how.clone(),
            catalog.runtimes[1].brand
        ),
        (
            "codex",
            Some(
                althar_words::words()
                    .app
                    .conversation
                    .models
                    .how(device().this)
                    .unknown
                    .clone()
            ),
            Some(Brand::Codex)
        )
    );
    assert_eq!(
        choice_of(&key_of(
            "opencode",
            Some("anthropic/claude-sonnet:thinking")
        )),
        (
            "opencode".to_owned(),
            Some("anthropic/claude-sonnet:thinking".to_owned())
        )
    );
    assert_eq!(
        choice_of(&key_of("codex", None)),
        ("codex".to_owned(), None)
    );
}

#[test]
fn say_whose_a_shared_name_is_keep_a_provider_apart_put_back_a_family_a_name_leaves_out_and_carry_the_makers_mark()
 {
    let mut local = plain("local", "My own");
    local["efforts"] = json!([{ "id": "xhigh", "name": "Xhigh" }]);
    let opencode = opencode_models(vec![
        plain("anthropic/opus", "Opus"),
        plain("qwen/qwen3-coder", "qwen/Qwen3 Coder"),
        local,
        plain("opencode/big-pickle", "OpenCode Zen/Big Pickle"),
        plain("other/big-pickle", "Other / Big Pickle"),
        plain("acme/kimi-k3", "Acme/Kimi K3"),
        plain("zeta/kimi-k3", "Zeta/Kimi K3"),
        plain("openai/gpt-6-sol", "OpenAI/6 Sol"),
        plain("gemini-3-pro", "3 Pro"),
        plain("v2", "2"),
        plain(
            "opencode-go/deepseek-v4.1-flash",
            "opencode-go/DeepSeek V4.1 Flash",
        ),
        plain(
            "opencode-zen/deepseek-v4.1-flash",
            "opencode-zen/DeepSeek V4.1 Flash",
        ),
        plain("opencode-go/glm-5.3", "opencode-go/GLM-5.3"),
    ]);
    let all_agents: Vec<AgentStatus> = signed_in()
        .into_iter()
        .chain([status("opencode", "OpenCode", "signed_in", true)])
        .collect();
    let known = with(&models(), opencode);
    let both = catalog_of(&known, &all_agents, Keeping::default());
    let by = |id: &str| named(&both, id);
    // A name is as people know it, whichever agent runs the model.
    assert_eq!(by("claude-code:opus").name, "Claude Opus");
    assert_eq!(by("opencode:anthropic/opus").short, "Opus");
    let qwen = by("opencode:qwen/qwen3-coder");
    assert_eq!(
        (qwen.name.as_str(), qwen.short.as_str(), qwen.mark),
        ("Qwen3 Coder", "Qwen3 Coder", Some(Brand::Alibaba))
    );
    assert_eq!(qwen.route, None);
    assert_eq!(by("opencode:local").mark, None);
    // Two entries with one name say where each runs, in words: the provider that names the agent, or else the provider.
    let (zen, other) = (
        by("opencode:opencode/big-pickle"),
        by("opencode:other/big-pickle"),
    );
    assert_eq!(
        (zen.name.as_str(), zen.route.as_deref(), zen.via.as_deref()),
        ("Big Pickle", Some("OpenCode Zen"), Some("via OpenCode Zen"))
    );
    assert_eq!(
        (
            other.name.as_str(),
            other.route.as_deref(),
            other.via.as_deref()
        ),
        ("Big Pickle", Some("OpenCode"), Some("via OpenCode"))
    );
    assert_eq!(
        (
            by("opencode:acme/kimi-k3").route.as_deref(),
            by("opencode:zeta/kimi-k3").route.as_deref()
        ),
        (Some("Acme"), Some("Zeta"))
    );
    // Where a model is only named, not chosen, it is named alone; the hover says the way.
    let alone = catalog_of(
        &known,
        &all_agents,
        Keeping {
            apart: false,
            ..Keeping::default()
        },
    );
    let pickle = named(&alone, "opencode:other/big-pickle");
    assert_eq!(
        (
            pickle.name.as_str(),
            pickle.via.as_deref(),
            pickle.route.as_deref()
        ),
        ("Big Pickle", Some("via OpenCode"), None)
    );
    // A provider that names the agent keeps its route on hover, even where the name is only shown on a line.
    let flash = named(&alone, "opencode:opencode-go/deepseek-v4.1-flash");
    assert_eq!(
        (flash.name.as_str(), flash.via.as_deref()),
        ("DeepSeek V4.1 Flash", Some("via OpenCode Go"))
    );
    assert_eq!(
        (
            by("opencode:openai/gpt-6-sol").name.as_str(),
            by("opencode:gemini-3-pro").name.as_str(),
            by("opencode:v2").name.as_str()
        ),
        ("GPT-6 Sol", "Gemini 3 Pro", "2")
    );
    assert_eq!(named(&alone, "opencode:openai/gpt-6-sol").name, "GPT-6 Sol");
    // A chip never carries a raw provider id: the plain name, the provider in words only where the model is offered twice.
    let (go, zen) = (
        by("opencode:opencode-go/deepseek-v4.1-flash"),
        by("opencode:opencode-zen/deepseek-v4.1-flash"),
    );
    assert_eq!(
        (go.short.as_str(), go.route.as_deref()),
        ("DeepSeek V4.1 Flash", Some("OpenCode Go"))
    );
    assert_eq!(
        (zen.short.as_str(), zen.route.as_deref()),
        ("DeepSeek V4.1 Flash", Some("OpenCode Zen"))
    );
    assert_eq!(by("opencode:opencode-go/glm-5.3").short, "GLM-5.3");
    assert_eq!(by("opencode:opencode-go/glm-5.3").route, None);
    // Each model has effort levels of its own, and some none; levels an agent runs together are written apart.
    assert_eq!(by("opencode:local").efforts, ["Extra high"]);
    assert!(by("opencode:v2").efforts.is_empty());
    assert_eq!(
        (
            effort_name(&both, "opencode:local", Some("xhigh")),
            effort_id(&both, "opencode:local", "Extra high")
        ),
        (Some("Extra high".to_owned()), "xhigh".to_owned())
    );
    assert_eq!(
        (
            effort_name(&both, "opencode:v2", Some("xhigh")),
            effort_id(&both, "opencode:v2", "Extra high")
        ),
        (None, "Extra high".to_owned())
    );
    let last = both.runtimes.last().unwrap();
    assert_eq!(
        (
            last.id.as_str(),
            last.name.as_str(),
            last.how.clone(),
            last.brand
        ),
        ("opencode", "OpenCode", None, None)
    );
    assert_eq!(
        [
            maker_of("opencode", "gemini-3-pro"),
            maker_of("opencode", "o4-mini"),
            maker_of("codex", "whatever")
        ],
        [
            Some(Brand::Google),
            Some(Brand::OpenAI),
            Some(Brand::OpenAI)
        ]
    );
}

#[test]
fn offer_nothing_of_an_agent_whose_every_model_is_switched_off_not_its_own_default() {
    let mut codex = models()[1].clone();
    codex.blocked = codex.models.iter().map(|model| model.id.clone()).collect();
    let off = catalog_of(&[codex], &signed_in(), Keeping::default());
    assert!(!off.models.iter().any(|info| info.runtime == "codex"));
}

#[test]
fn leave_out_an_agent_the_person_turned_off_its_models_and_itself_but_where_models_are_only_named()
{
    let mut off = models();
    off[1].off = Some(true);
    let shown = catalog_of(&off, &signed_in(), Keeping::default());
    assert!(!shown.models.iter().any(|info| info.runtime == "codex"));
    assert!(!shown.runtimes.iter().any(|runtime| runtime.id == "codex"));
    // Its switched-off models kept too, it is still out: no picker offers it.
    let blocked = catalog_of(
        &off,
        &signed_in(),
        Keeping {
            with_blocked: true,
            ..Keeping::default()
        },
    );
    assert!(!blocked.runtimes.iter().any(|runtime| runtime.id == "codex"));
    // Named, a model of it keeps its name.
    let named_only = catalog_of(
        &off,
        &signed_in(),
        Keeping {
            with_blocked: true,
            with_off: true,
            ..Keeping::default()
        },
    );
    assert!(named_only.models.iter().any(|info| info.runtime == "codex"));
    // On again, it is offered as before.
    let on: Vec<AgentModels> = off
        .into_iter()
        .map(|mut offered| {
            offered.off = Some(false);
            offered
        })
        .collect();
    let again = catalog_of(&on, &signed_in(), Keeping::default());
    assert!(again.runtimes.iter().any(|runtime| runtime.id == "codex"));
}

#[test]
fn leave_out_an_agent_that_isnt_installed_its_own_default_its_pin_and_its_count() {
    // Junie has no status command: not installed, its sign-in is only unknown.
    let junie = status("junie", "Junie", "unknown", false);
    let without_open_code: Vec<AgentStatus> = vec![
        status("claude-code", "Claude Code", "signed_in", true),
        status("codex", "Codex", "unknown", true),
        status("opencode", "OpenCode", "unknown", false),
        junie.clone(),
    ];
    let offered: Vec<AgentStatus> = without_open_code.into_iter().filter(can_pick).collect();
    assert_eq!(
        offered
            .iter()
            .map(|agent| agent.id.as_str())
            .collect::<Vec<_>>(),
        ["claude-code", "codex"]
    );
    let without = catalog_of(&[], &offered, Keeping::default());
    assert_eq!(
        without
            .models
            .iter()
            .map(|info| info.name.as_str())
            .collect::<Vec<_>>(),
        ["Claude Code default", "Codex default"]
    );
    assert_eq!(without.models.len(), 2);
    assert_eq!(default_pins(&without), ["claude-code:", "codex:"]);
    // Installed, it is offered again.
    let installed = AgentStatus {
        installed: true,
        ..junie
    };
    let again = catalog_of(
        &[],
        &[offered.clone(), vec![installed]].concat(),
        Keeping::default(),
    );
    assert!(again.models.iter().any(|info| info.name == "Junie default"));
}

#[test]
fn stand_for_an_agent_whose_models_arent_known_yet_by_its_own_default() {
    let unknown = catalog_of(&[], &signed_in(), Keeping::default());
    assert_eq!(
        unknown
            .models
            .iter()
            .map(|info| (info.id.as_str(), info.name.as_str()))
            .collect::<Vec<_>>(),
        [
            ("claude-code:", "Claude Code default"),
            ("codex:", "Codex default")
        ]
    );
    assert_eq!(info_of(&unknown, "codex", None).id, "codex:");
    assert_eq!(default_pins(&unknown), ["claude-code:", "codex:"]);
}

#[test]
fn name_a_model_the_agent_doesnt_list_from_its_id_a_version_it_writes_with_dashes_as_people_write_it_claude_opus_5_5_never_opus_5_5()
 {
    let catalog = catalog();
    let named = |model: &str| info_of(&catalog, "claude-code", Some(model)).name;
    assert_eq!(named("claude-opus-5-5"), "Claude Opus 5.5");
    assert_eq!(named("claude-sonnet-5-5"), "Claude Sonnet 5.5");
    assert_eq!(named("claude-3-5-sonnet"), "Claude 3.5 Sonnet");
    assert_eq!(named("gemini-2-5-pro"), "Gemini 2.5 Pro");
    assert_eq!(named("opencode-go/glm-5-3"), "GLM 5.3");
    // A version already dotted, a lone number, and a date stay as they are.
    assert_eq!(
        named("opencode-go/deepseek-v4.1-flash"),
        "DeepSeek V4.1 Flash"
    );
    assert_eq!(named("gpt-6-sol"), "GPT 6 Sol");
    assert_eq!(
        named("claude-sonnet-4-20250514"),
        "Claude Sonnet 4 20250514"
    );
    assert_eq!(named("o3-mini-2025-01-31"), "O3 Mini 2025 01 31");
    assert_eq!(
        model_name(&catalog, "claude-code", Some("claude-opus-5-5")).as_deref(),
        Some("Claude Opus 5.5")
    );
}

#[test]
fn show_a_choice_as_its_model_what_its_agent_is_on_or_as_it_was_set() {
    let catalog = catalog();
    assert_eq!(
        info_of(&catalog, "claude-code", Some("sonnet")).name,
        "Claude Sonnet"
    );
    assert_eq!(info_of(&catalog, "codex", None).id, "codex:gpt-5.2-codex");
    // One the agent no longer lists, and an agent the picker doesn't offer.
    let gone = info_of(&catalog, "codex", Some("gpt-4.1"));
    assert_eq!(
        gone,
        althar_window::shared::models::catalog::ModelInfo {
            id: "codex:gpt-4.1".into(),
            name: "GPT 4.1".into(),
            short: "GPT 4.1".into(),
            runtime: "codex".into(),
            efforts: vec![],
            via: Some("via Codex".into()),
            mark: Some(Brand::OpenAI),
            note: None,
            route: None,
        }
    );
    let opencode = info_of(&catalog, "opencode", None);
    assert_eq!(
        (opencode.id.as_str(), opencode.name.as_str()),
        ("opencode:", "opencode")
    );
    assert_eq!(
        default_pins(&catalog),
        ["claude-code:default", "codex:gpt-5.2-codex"]
    );
    assert_eq!(
        (
            model_name(&catalog, "claude-code", Some("sonnet")),
            model_name(&catalog, "claude-code", Some("default"))
        ),
        (Some("Sonnet".to_owned()), None)
    );
    assert_eq!(
        (
            model_name(&catalog, "codex", Some("gpt-4.1")),
            model_name(&catalog, "codex", None)
        ),
        (Some("GPT 4.1".to_owned()), None)
    );
    let mut codex = models()[1].clone();
    codex.models = vec![serde_json::from_value(plain("gpt-6-sol", "6 Sol")).unwrap()];
    let sol = catalog_of(&[codex], &signed_in(), Keeping::default());
    assert_eq!(
        model_name(&sol, "codex", Some("gpt-6-sol")).as_deref(),
        Some("GPT-6 Sol")
    );
    // An agent's own default has the efforts of the model it is on.
    assert_eq!(
        (
            effort_name(&catalog, "codex:", Some("extra-high")),
            effort_name(&catalog, "codex:gpt-5.2", None)
        ),
        (Some("Extra high".to_owned()), None)
    );
    assert_eq!(
        (
            effort_id(&catalog, "codex:gpt-5.2", "Extra high"),
            effort_id(&catalog, "opencode:", "Deep")
        ),
        ("extra-high".to_owned(), "Deep".to_owned())
    );
}

#[test]
fn name_a_model_by_the_id_it_was_stored_as_before_or_without_its_provider_being_listed() {
    let flash = || plain("deepseek-v4.1-flash", "DeepSeek V4.1 Flash");
    let all = agents();
    let route = |catalog: &Catalog, model: &str| info_of(catalog, "opencode", Some(model));
    // Stored with the provider before its id, as OpenCode does, while the list names it without.
    let bare = catalog_of(
        &with(&models(), opencode_models(vec![flash()])),
        &all,
        Keeping::default(),
    );
    let info = route(&bare, "opencode-go/deepseek-v4.1-flash");
    assert_eq!(
        (
            info.id.as_str(),
            info.name.as_str(),
            info.short.as_str(),
            info.mark,
            info.via.as_deref()
        ),
        (
            "opencode:deepseek-v4.1-flash",
            "DeepSeek V4.1 Flash",
            "DeepSeek V4.1 Flash",
            Some(Brand::DeepSeek),
            Some("via OpenCode Go")
        )
    );
    // Listed with the provider before its id, while it was stored without.
    let prefixed = catalog_of(
        &with(
            &models(),
            opencode_models(vec![plain(
                "opencode-go/deepseek-v4.1-flash",
                "opencode-go/DeepSeek V4.1 Flash",
            )]),
        ),
        &all,
        Keeping::default(),
    );
    let info = route(&prefixed, "deepseek-v4.1-flash");
    assert_eq!(
        (info.name.as_str(), info.via.as_deref()),
        ("DeepSeek V4.1 Flash", Some("via OpenCode Go"))
    );
    // Before the agent has said what it offers: people's words, never the raw slug.
    let probing = catalog_of(
        &with(&models(), opencode_models(vec![])),
        &all,
        Keeping::default(),
    );
    let info = route(&probing, "opencode-go/deepseek-v4.1-flash");
    assert_eq!(
        (
            info.name.as_str(),
            info.short.as_str(),
            info.mark,
            info.via.as_deref()
        ),
        (
            "DeepSeek V4.1 Flash",
            "DeepSeek V4.1 Flash",
            Some(Brand::DeepSeek),
            Some("via OpenCode Go")
        )
    );
    // Nothing names it at all: still readable, without the provider.
    assert_eq!(route(&probing, "acme/new-model").name, "New Model");
    // Go and Zen are different routes: a Go id the list lacks never borrows Zen's entry.
    let zen_only = catalog_of(
        &with(
            &models(),
            opencode_models(vec![plain(
                "opencode-zen/deepseek-v4.1-flash",
                "opencode-zen/DeepSeek Zen",
            )]),
        ),
        &all,
        Keeping::default(),
    );
    let info = route(&zen_only, "opencode-go/deepseek-v4.1-flash");
    assert_eq!(
        (info.id.as_str(), info.name.as_str(), info.via.as_deref()),
        (
            "opencode:opencode-go/deepseek-v4.1-flash",
            "DeepSeek V4.1 Flash",
            Some("via OpenCode Go")
        )
    );
    // Both routes listed: each keeps its own, and an exact id wins over an earlier bare match.
    let both_routes = catalog_of(
        &with(
            &models(),
            opencode_models(vec![
                plain(
                    "opencode-zen/deepseek-v4.1-flash",
                    "opencode-zen/DeepSeek Zen",
                ),
                plain("opencode-go/deepseek-v4.1-flash", "opencode-go/DeepSeek Go"),
            ]),
        ),
        &all,
        Keeping {
            apart: false,
            ..Keeping::default()
        },
    );
    let go = route(&both_routes, "opencode-go/deepseek-v4.1-flash");
    assert_eq!(
        (go.name.as_str(), go.via.as_deref()),
        ("DeepSeek Go", Some("via OpenCode Go"))
    );
    let zen = route(&both_routes, "opencode-zen/deepseek-v4.1-flash");
    assert_eq!(
        (zen.name.as_str(), zen.via.as_deref()),
        ("DeepSeek Zen", Some("via OpenCode Zen"))
    );
    assert_eq!(
        model_name(
            &both_routes,
            "opencode",
            Some("opencode-go/deepseek-v4.1-flash")
        )
        .as_deref(),
        Some("DeepSeek Go")
    );
}

#[test]
fn pass_over_a_default_effort_the_model_no_longer_offers_as_the_runtime_does_when_it_starts() {
    let mut known = models();
    known[1].defaults =
        serde_json::from_value(json!([{ "model": "gpt-5.2", "effort": "max" }])).unwrap();
    let gone = catalog_of(&known, &signed_in(), Keeping::default());
    let info = named(&gone, "codex:gpt-5.2").clone();
    assert_eq!(default_effort_of(&gone, &info).as_deref(), Some("Medium"));
}

#[test]
fn carry_the_persons_default_effort_for_each_model_or_else_the_one_it_starts_at() {
    let mut known = models();
    known[1].defaults =
        serde_json::from_value(json!([{ "model": "gpt-5.2", "effort": "extra-high" }])).unwrap();
    let kept = catalog_of(&known, &signed_in(), Keeping::default());
    assert_eq!(
        kept.defaults
            .iter()
            .map(|(key, effort)| (key.as_str(), effort.as_str()))
            .collect::<Vec<_>>(),
        [("codex:gpt-5.2", "extra-high")]
    );
    let info = |id: &str| named(&kept, id).clone();
    assert_eq!(
        default_effort_of(&kept, &info("codex:gpt-5.2")).as_deref(),
        Some("Extra high")
    );
    assert_eq!(
        default_effort_of(&kept, &info("codex:gpt-5.2-codex")).as_deref(),
        Some("Medium")
    );
    // Until the one it starts at is known, what its agent is on, for the model it is on only.
    let mut known = models();
    known[1].effort = Some("high".into());
    for model in &mut known[1].models {
        model.effort = None;
    }
    let seen = catalog_of(&known, &signed_in(), Keeping::default());
    let on = |id: &str| named(&seen, id).clone();
    assert_eq!(
        default_effort_of(&seen, &on("codex:gpt-5.2-codex")).as_deref(),
        Some("High")
    );
    assert_eq!(default_effort_of(&seen, &on("codex:gpt-5.2")), None);
    // That is no start effort: it may be what its latest session was asked, and a new one isn't started on it.
    assert_eq!(start_effort_of(&seen, &on("codex:gpt-5.2-codex")), None);
}

// Moving a running thread to a choice.

fn choice(agent: &str, model: Option<&str>, effort: Option<&str>) -> Choice {
    Choice::new(agent, model, effort)
}

/// What the fake calls were made with, without their command ids.
fn made(opened: &support::Opened, tag: &str) -> Vec<Value> {
    opened
        .calls
        .made_of(tag)
        .into_iter()
        .map(|mut payload| {
            payload.as_object_mut().unwrap().remove("commandId");
            payload
        })
        .collect()
}

fn calls_of(opened: &support::Opened) -> Calls {
    opened.workspace.calls().clone()
}

fn accept_moves(opened: &support::Opened) {
    for tag in ["SetModel", "SetEffort", "SetAgent"] {
        opened.calls.accept(tag);
    }
    opened.calls.answer("SwitchAgent", |_| Ok(json!("msg_1")));
}

#[test]
fn changes_only_what_changed_or_hands_it_to_another_agent() {
    let opened = opened();
    accept_moves(&opened);
    let calls = calls_of(&opened);
    let on = choice("claude-code", Some("opus"), Some("high"));
    let go = |next: Choice| {
        opened.runtime.finish({
            let calls = calls.clone();
            let on = on.clone();
            async move { move_to(&calls, "th1", &on, &next, None).await }
        })
    };
    go(Choice {
        model: None,
        ..on.clone()
    })
    .unwrap();
    go(Choice {
        effort: None,
        ..on.clone()
    })
    .unwrap();
    let counts: Vec<usize> = ["SetModel", "SetEffort", "SwitchAgent"]
        .iter()
        .map(|tag| opened.calls.made_of(tag).len())
        .collect();
    assert_eq!(counts, [0, 0, 0]);
    go(choice("claude-code", Some("sonnet"), Some("low"))).unwrap();
    assert_eq!(
        made(&opened, "SetModel"),
        [json!({ "threadId": "th1", "agentId": "claude-code", "model": "sonnet" })]
    );
    assert_eq!(
        made(&opened, "SetEffort"),
        [json!({ "threadId": "th1", "agentId": "claude-code", "effort": "low" })]
    );
    go(choice("codex", None, Some("low"))).unwrap();
    assert_eq!(
        made(&opened, "SwitchAgent"),
        [json!({ "threadId": "th1", "agentId": "codex", "effort": "low" })]
    );
}

#[test]
fn keeps_the_session_of_the_agent_it_is_with_picked_back_from_another_waiting_to_take_its_next_turn()
 {
    let opened = opened();
    accept_moves(&opened);
    let calls = calls_of(&opened);
    let go = |current: &Choice, next: Choice, holding: &Choice| {
        let (calls, current, holding) = (calls.clone(), current.clone(), holding.clone());
        opened
            .runtime
            .finish(async move { move_to(&calls, "th1", &current, &next, Some(&holding)).await })
            .unwrap();
    };
    // On Codex, with OpenCode waiting to take over: back to Codex, then to another of its models.
    let codex = choice("codex", Some("gpt-6.1-terra"), Some("xhigh"));
    let waiting = choice("opencode", Some("opencode/gpt-6.2-sol"), Some("xhigh"));
    go(
        &waiting,
        choice("codex", Some("gpt-6.1-terra"), Some("xhigh")),
        &codex,
    );
    go(
        &codex,
        choice("codex", Some("gpt-6.1-sol"), Some("high")),
        &codex,
    );
    assert!(opened.calls.made_of("SwitchAgent").is_empty());
    // Each pick names its agent, so one made while another takes the thread over is never set on that one.
    assert_eq!(
        made(&opened, "SetModel"),
        [
            json!({ "threadId": "th1", "agentId": "codex", "model": "gpt-6.1-terra" }),
            json!({ "threadId": "th1", "agentId": "codex", "model": "gpt-6.1-sol" }),
        ]
    );
    let sent: Vec<Value> = made(&opened, "SetEffort")
        .iter()
        .map(|input| input["effort"].clone())
        .collect();
    assert_eq!(sent, [json!("xhigh"), json!("high")]);
    // Another agent still takes over, and one picked while a switch to it is under way moves that switch's session.
    let claude = choice("claude-code", Some("opus"), Some("high"));
    go(
        &claude,
        choice("claude-code", Some("sonnet"), Some("high")),
        &claude,
    );
    go(
        &choice("codex", Some("gpt-6.1-sol"), Some("high")),
        choice("claude-code", Some("opus"), None),
        &codex,
    );
    assert_eq!(
        made(&opened, "SwitchAgent"),
        [json!({ "threadId": "th1", "agentId": "claude-code", "model": "opus" })]
    );
    assert_eq!(
        made(&opened, "SetModel").last().unwrap(),
        &json!({ "threadId": "th1", "agentId": "claude-code", "model": "sonnet" })
    );
}

#[test]
fn tells_the_runtime_the_agent_is_back_where_it_tells_neither_its_model_nor_its_effort() {
    let opened = opened();
    accept_moves(&opened);
    let calls = calls_of(&opened);
    // An agent with no model or effort to pick, picked back over OpenCode waiting to take over: picked as itself.
    let plain_agent = choice("acp-rpc", None, None);
    opened
        .runtime
        .finish(async move {
            move_to(
                &calls,
                "th1",
                &choice("opencode", Some("small"), None),
                &choice("acp-rpc", None, None),
                Some(&plain_agent),
            )
            .await
        })
        .unwrap();
    assert_eq!(
        made(&opened, "SetAgent"),
        [json!({ "threadId": "th1", "agentId": "acp-rpc" })]
    );
    assert!(opened.calls.made_of("SetModel").is_empty());
    assert!(opened.calls.made_of("SetEffort").is_empty());
    assert!(opened.calls.made_of("SwitchAgent").is_empty());
}

#[test]
fn tells_the_runtime_the_agent_is_back_when_picked_back_as_it_is_with_nothing_of_its_own_chosen() {
    let opened = opened();
    accept_moves(&opened);
    let calls = calls_of(&opened);
    // OpenCode waits to take over; the person picks Codex again, leaving its model and effort as Codex holds them.
    let codex = choice("codex", Some("gpt-6.1-terra"), Some("xhigh"));
    opened
        .runtime
        .finish(async move {
            move_to(
                &calls,
                "th1",
                &choice("opencode", Some("small"), None),
                &choice("codex", None, None),
                Some(&codex),
            )
            .await
        })
        .unwrap();
    assert!(opened.calls.made_of("SwitchAgent").is_empty());
    assert_eq!(
        made(&opened, "SetModel"),
        [json!({ "threadId": "th1", "agentId": "codex", "model": "gpt-6.1-terra" })]
    );
    assert_eq!(
        made(&opened, "SetEffort"),
        [json!({ "threadId": "th1", "agentId": "codex", "effort": "xhigh" })]
    );
    assert!(opened.calls.made_of("SetAgent").is_empty());
}

// The person's pins.

#[test]
fn start_from_the_pins_shown_and_are_kept_in_this_windows_storage() {
    let saved = Saved::in_memory();
    assert_eq!(ModelPrefs::read(&saved).pins, None);
    toggle_pin(&saved, "codex:gpt-5.2", &["claude-code:default".to_owned()]);
    toggle_pin(&saved, "claude-code:default", &["ignored".to_owned()]);
    assert_eq!(
        ModelPrefs::read(&saved).pins,
        Some(vec!["codex:gpt-5.2".to_owned()])
    );
    assert_eq!(
        saved.get("althar.models").as_deref(),
        Some(r#"{"pins":["codex:gpt-5.2"]}"#)
    );
}

#[test]
fn are_read_again_from_storage_and_what_isnt_theirs_is_left_out() {
    let saved = Saved::in_memory();
    saved.set(
        "althar.models",
        json!({ "pins": ["a", "b"], "efforts": { "codex:x": "low" } }).to_string(),
    );
    assert_eq!(
        ModelPrefs::read(&saved).pins,
        Some(vec!["a".to_owned(), "b".to_owned()])
    );
    saved.set("althar.models", json!({ "pins": [1, "a"] }).to_string());
    assert_eq!(ModelPrefs::read(&saved).pins, None);
}

#[test]
fn are_none_where_storage_holds_something_else_or_cant_be_read_or_written() {
    let saved = Saved::in_memory();
    saved.set("althar.models", "{not json");
    assert_eq!(ModelPrefs::read(&saved).pins, None);
    saved.set("althar.models", "\"a string\"");
    assert_eq!(ModelPrefs::read(&saved).pins, None);
    // Kept for this window only (a `Saved` that can't be written keeps what it was given in memory).
    toggle_pin(&saved, "codex:x", &[]);
    assert_eq!(
        ModelPrefs::read(&saved).pins,
        Some(vec!["codex:x".to_owned()])
    );
}

// A worker's models (ADR-103).

fn worker(value: Value) -> ProjectWorker {
    let mut base = json!({ "workerId": "w1", "busy": false, "providers": [] });
    base.as_object_mut()
        .unwrap()
        .extend(value.as_object().unwrap().clone());
    serde_json::from_value(base).unwrap()
}

fn named_agents(ids: &[(&str, &str)]) -> Vec<AgentStatus> {
    ids.iter()
        .map(|(id, name)| status(id, name, "signed_in", true))
        .collect()
}

#[test]
fn offers_only_its_agents_signed_in_there_and_of_each_the_models_it_offers_there() {
    let known = vec![
        offered(json!({
            "agentId": "claude-code",
            "models": [
                plain("opus", "Opus"),
                { "id": "sonnet", "name": "Sonnet", "description": null, "efforts": [{ "id": "high", "name": "High" }], "effort": null },
            ],
            "model": "opus", "effort": null, "defaults": [], "blocked": [], "probing": false, "images": true
        })),
        offered(json!({
            "agentId": "codex", "models": [plain("gpt", "GPT")], "model": "gpt", "effort": null,
            "defaults": [], "blocked": [], "probing": false, "images": true
        })),
    ];
    let there = worker(json!({
        "providers": ["claude-code", "codex"],
        "signedIn": ["claude-code"],
        "readiness": {
            "sandbox": { "starts": true }, "tools": [],
            "agents": [{ "providerId": "claude-code", "starts": true }],
            "models": [{ "providerId": "claude-code", "models": [{ "id": "sonnet", "name": "Sonnet" }, { "id": "haiku", "name": "Haiku" }] }]
        }
    }));
    let (known, agents) = on_worker(
        &known,
        &named_agents(&[("claude-code", "Claude Code"), ("codex", "Codex")]),
        &there,
    );
    assert_eq!(
        agents
            .iter()
            .map(|agent| agent.id.as_str())
            .collect::<Vec<_>>(),
        ["claude-code"]
    );
    assert_eq!(
        known[0]
            .models
            .iter()
            .map(|model| model.id.as_str())
            .collect::<Vec<_>>(),
        ["sonnet", "haiku"]
    );
    // What the workspace knows of a model it has too stays with it.
    assert_eq!(
        serde_json::to_value(&known[0].models[0].efforts).unwrap(),
        json!([{ "id": "high", "name": "High" }])
    );
}

#[test]
fn leaves_out_an_agent_turned_off_on_the_home_as_every_picker_on_this_computer_does() {
    let home = vec![offered(json!({
        "agentId": "opencode",
        "models": [plain("opencode/gemini-4-carbon", "Gemini 4 Carbon")],
        "model": "opencode/gemini-4-carbon", "effort": null, "defaults": [], "blocked": [], "off": true,
        "probing": false, "images": true
    }))];
    let there = worker(json!({
        "providers": ["claude-code", "opencode"],
        "readiness": {
            "sandbox": { "starts": true }, "tools": [],
            "agents": [{ "providerId": "claude-code", "starts": true }, { "providerId": "opencode", "starts": true }],
            "models": [
                { "providerId": "opencode", "models": [{ "id": "opencode/gemini-4-carbon", "name": "Gemini 4 Carbon" }] },
                { "providerId": "claude-code", "models": [{ "id": "opus", "name": "Opus" }] }
            ]
        }
    }));
    let (known, agents) = on_worker(
        &home,
        &named_agents(&[("claude-code", "Claude Code"), ("opencode", "OpenCode")]),
        &there,
    );
    assert_eq!(
        known
            .iter()
            .find(|one| one.agent_id == "opencode")
            .unwrap()
            .off,
        Some(true)
    );
    let shown = catalog_of(&known, &agents, Keeping::default());
    assert!(!shown.models.iter().any(|info| info.runtime == "opencode"));
    assert_eq!(
        shown
            .runtimes
            .iter()
            .map(|runtime| runtime.id.as_str())
            .collect::<Vec<_>>(),
        ["claude-code"]
    );
}

#[test]
fn offers_models_the_workspace_hasnt_seen_and_leaves_out_agents_the_worker_hasnt_checked() {
    let home = vec![offered(json!({
        "agentId": "claude-code", "models": [plain("opus", "Opus")], "model": "opus", "effort": null,
        "defaults": [], "blocked": [], "probing": false, "images": true
    }))];
    let agents = named_agents(&[("claude-code", "Claude Code"), ("codex", "Codex")]);
    let there = worker(json!({
        "providers": ["claude-code", "codex"],
        "readiness": {
            "sandbox": { "starts": true }, "tools": [],
            "agents": [{ "providerId": "codex", "starts": true }],
            "models": [{ "providerId": "codex", "models": [{ "id": "gpt-6.2-sol", "name": "GPT-6.2 Sol" }] }]
        }
    }));
    let (known, _) = on_worker(&home, &agents, &there);
    // Codex, which the workspace hasn't read: the worker's own list.
    let codex = known.iter().find(|one| one.agent_id == "codex").unwrap();
    assert_eq!(
        codex
            .models
            .iter()
            .map(|model| (model.id.as_str(), model.name.as_str()))
            .collect::<Vec<_>>(),
        [("gpt-6.2-sol", "GPT-6.2 Sol")]
    );
    assert_eq!(codex.model.as_deref(), Some("gpt-6.2-sol"));
    // Claude Code has no startup check, so it isn't offered even as a default.
    assert!(known.iter().all(|one| one.agent_id != "claude-code"));
    // Where the worker offers the model the workspace is on, it stays on it, at its effort.
    let mut on_high = home[0].clone();
    on_high.effort = Some("high".into());
    let there = worker(json!({
        "providers": ["claude-code"],
        "readiness": {
            "sandbox": { "starts": true }, "tools": [],
            "agents": [{ "providerId": "claude-code", "starts": true }],
            "models": [{ "providerId": "claude-code", "models": [{ "id": "sonnet", "name": "Sonnet" }, { "id": "opus", "name": "Opus" }] }]
        }
    }));
    let (same, _) = on_worker(&[on_high], &agents, &there);
    assert_eq!(
        (same[0].model.as_deref(), same[0].effort.as_deref()),
        (Some("opus"), Some("high"))
    );
}

#[test]
fn a_stuck_step_is_handed_to_another_maker_than_the_one_that_failed() {
    let catalog = catalog();
    let failed = named(&catalog, "claude-code:opus").clone();
    let pins = vec!["claude-code:sonnet".to_owned(), "codex:gpt-5.2".to_owned()];
    let handed = althar_window::shared::models::catalog::hand_on_models(
        &catalog,
        &pins,
        StuckStep {
            failed: Some(&failed),
            avoid_agent: None,
        },
    );
    assert_eq!(
        handed
            .iter()
            .map(|info| info.id.as_str())
            .collect::<Vec<_>>(),
        ["codex:gpt-5.2", "claude-code:sonnet"]
    );
    let away = althar_window::shared::models::catalog::hand_on_models(
        &catalog,
        &pins,
        StuckStep {
            failed: None,
            avoid_agent: Some("claude-code"),
        },
    );
    assert_eq!(
        away.iter().map(|info| info.id.as_str()).collect::<Vec<_>>(),
        ["codex:gpt-5.2", "claude-code:sonnet"]
    );
}
