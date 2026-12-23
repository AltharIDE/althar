//! `setup/AgentTabs`: `<AgentTabs value onValueChange>` round an `<AgentTabList>` and an `<AgentTabPanel>`.
//!
//! The stories' own `Agents` keeps which agent is chosen and which are off round the Control Center's
//! `ControlDetail`, `Accounts`, `ModelSwitches` and `AgentInstall`.

use std::{collections::BTreeSet, rc::Rc};

use althar_kit::{ActiveTheme as _, primitives::HeadingLevel, theme::colour};
use althar_kit_setup::{
    AgentTab, AgentTabList, AgentTabPanel, AgentTabs, control_center::ControlDetail,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::control_center_settings::{drawn, fixture, mock, one};
use crate::{
    data::{FnRef, Value},
    tree::{Props, Registry},
};

const STORIES: &str = "src/setup/AgentTabs/AgentTabs.stories.tsx";

const MODULE: &str = "src/setup/AgentTabs/AgentTabs.tsx";

pub fn register(registry: &mut Registry) {
    registry.local(STORIES, "Agents", agents);
    registry.component(MODULE, "AgentTabs", agent_tabs);
    registry.component(MODULE, "AgentTabList", agent_tab_list);
    registry.component(MODULE, "AgentTabPanel", agent_tab_panel);
}

fn agent_tabs(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut tabs = AgentTabs::new(props.text("value"), props.children());
    if let Some(on) = props.handler("onValueChange") {
        tabs = tabs.on_value_change(move |id, _, _| on.call(id.to_string()));
    }
    tabs.into_any_element()
}

#[derive(Deserialize)]
struct ListProps {
    label: SharedString,
    agents: Vec<AgentTab>,
}

fn agent_tab_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let ListProps { label, agents } = props.de();
    AgentTabList::new(props.id(), label, agents).into_any_element()
}

fn agent_tab_panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let agent: AgentTab = props
        .get("agent")
        .expect("an AgentTabPanel is given its agent");
    let mut panel = AgentTabPanel::new(props.id(), agent, props.children());
    if let Some(aside) = props.node("aside") {
        panel = panel.aside(aside);
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        panel = panel.heading_level(match level {
            1 => HeadingLevel::H1,
            2 => HeadingLevel::H2,
            3 => HeadingLevel::H3,
            4 => HeadingLevel::H4,
            5 => HeadingLevel::H5,
            _ => HeadingLevel::H6,
        });
    }
    if let Some(on) = props.handler("onUse") {
        panel = panel.on_use(move |on_off, _, _| on.call(on_off));
    }
    panel.into_any_element()
}

/// The stories' `Agents`: which agent is chosen and which are off, kept here as its `useState` does.
fn agents(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let start = match props.text("value") {
        value if value.is_empty() => SharedString::from("codex"),
        value => value,
    };
    let off_at_first = props.get::<BTreeSet<String>>("off");
    let value = window.use_keyed_state((id.clone(), "value"), cx, |_, _| start);
    let off = window.use_keyed_state((id.clone(), "off"), cx, |_, _| {
        off_at_first.clone().unwrap_or_default()
    });
    let mut given = props
        .get::<Vec<Json>>("agents")
        .unwrap_or_else(|| fixture(props, "AGENT_TABS"));
    if off_at_first.is_some() {
        for agent in &mut given {
            if agent["id"]
                .as_str()
                .is_some_and(|id| off.read(cx).contains(id))
            {
                agent["off"] = json!(true);
            }
        }
    }
    let now = value.read(cx).clone();
    let chosen = given.iter().find(|agent| agent["id"] == json!(&*now));
    let mut detail = ControlDetail::new((id.clone(), "detail"), "Agents")
        .aside(format!("{} agents · 6 accounts", given.len()))
        .beside(one(
            props,
            "list",
            json!({
                "$element": "AgentTabList", "module": MODULE, "display": "flex",
                "props": { "label": "Agents", "agents": given.clone() },
            }),
        ))
        .on_back(|_, _, _| {});
    if let Some(chosen) = chosen {
        detail = detail.child(panel(props, chosen, &off_at_first, &off));
    }
    let heard = Value::Object(Rc::from(vec![(
        Rc::from("onValueChange"),
        Value::Fn(Rc::new(FnRef {
            name: "onValueChange".into(),
            mock: false,
            module: None,
        })),
    )]));
    let heard = Props::new(&heard, props.scope().clone()).handler("onValueChange");
    let tabs =
        AgentTabs::new(now, [detail.into_any_element()]).on_value_change(move |next, _, cx| {
            if let Some(heard) = &heard {
                heard.call(next.to_string());
            }
            value.update(cx, |value, cx| {
                *value = next;
                cx.notify();
            });
        });
    div()
        .w(px(props.get::<f32>("width").unwrap_or(696.)))
        .p(px(12.))
        .rounded(px(20.))
        .bg(colour(cx.theme().tokens.frost))
        .child(tabs)
        .into_any_element()
}

/// The chosen agent's panel: what installs it where it isn't on this machine, else its accounts, its models beside.
fn panel(
    props: &Props,
    chosen: &Json,
    off_at_first: &Option<BTreeSet<String>>,
    off: &gpui_kit::Entity<BTreeSet<String>>,
) -> AgentTabPanel {
    let agent: AgentTab =
        serde_json::from_value(chosen.clone()).expect("an agent as the fixtures write one");
    let name = agent.name.to_string();
    let inside = if agent.away {
        json!({
            "$element": "AgentInstall", "module": "src/setup/AgentInstall/AgentInstall.tsx", "display": "grid",
            "props": {
                "name": name, "brand": chosen["brand"], "size": "115 MB",
                "pinned": { "from": "Google", "version": "1.3.0" }, "onInstall": mock("onInstall"),
            },
        })
    } else {
        let accounts = if agent.id == "opencode" {
            json!([{ "id": "acc_main", "name": "main", "place": { "kind": "usual" },
                     "state": { "kind": "ready", "paid": "plan" } }])
        } else {
            json!({ "$fixture": "setup/setup#/ACCOUNTS" })
        };
        json!({
            "$element": "Accounts", "module": "src/setup/Accounts/Accounts.tsx",
            "display": "grid", "placing": "min-width: 0",
            "props": { "agent": name, "accounts": accounts, "onSignIn": mock("onSignIn"), "onAdd": mock("onAdd") },
        })
    };
    let id = agent.id.to_string();
    let mut panel =
        AgentTabPanel::new((props.id(), "panel"), agent, drawn(props, "inside", inside));
    if props.get::<bool>("models").unwrap_or(true) {
        panel = panel.aside(one(
            props,
            "models",
            json!({
                "$element": "ModelSwitches", "module": "src/setup/ModelSwitches/ModelSwitches.tsx",
                "display": "grid", "placing": "min-width: 0",
                "props": {
                    "agent": name, "models": { "$fixture": "setup/setup#/CODEX_MODELS" },
                    "off": ["gpt-5-mini"], "onChange": mock("onChange"),
                },
            }),
        ));
    }
    if off_at_first.is_some() {
        let off = off.clone();
        panel = panel.on_use(move |on, _, cx| {
            off.update(cx, |off, cx| {
                match on {
                    true => off.remove(&id),
                    false => off.insert(id.clone()),
                };
                cx.notify();
            });
        });
    }
    panel
}
