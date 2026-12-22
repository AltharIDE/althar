//! `setup/ControlCenter`'s stories' own `Settings`: settings as a consumer composes it, the modules sized by how much
//! each matters and each opened out in place. What it keeps (`open`, `agent`, `icon`, `awake`, `notify`, `credit`,
//! `place`) is kept here as its `useState` does, so a play that opens a module, steps back or turns a switch finds
//! what the web's does. What holds no state is written as the export writes it and drawn by the tree, so it is placed
//! as the same thing is in any other story.

use althar_kit::{
    foundations::IconName,
    primitives::{ChoiceOption, Choices, ChoicesLayout, IconButton, LinkButton, Switch},
};
use althar_kit_setup::{
    AgentTab, AgentTabs, AppVersion, AppVersionProps, CoAuthor, CoAuthorCommit, Connections,
    EdgePlaceOption, EdgePlaces, ServiceConnection, ServiceOption,
    control_center::{
        AgentGlance, ControlCenter, ControlDetail, ControlGrid, ControlLine, ControlLink,
        ControlMarks, ControlModule, ControlPart, ControlPicture, ControlPlace, ControlToggle,
        ControlTone, MarkGlance,
    },
};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div, px,
};
use serde::de::DeserializeOwned;
use serde_json::{Value as Json, json};

use crate::{
    data::{Data, Resolver, Value},
    tree::{Node, Props, Registry},
};

const STORIES: &str = "src/setup/ControlCenter/ControlCenter.stories.tsx";
const CENTER: &str = "src/setup/ControlCenter/ControlCenter.tsx";
const PREFERENCES: &str = "src/setup/Preferences/Preferences.tsx";

pub fn register(registry: &mut Registry) {
    registry.local(STORIES, "Settings", settings);
}

thread_local! {
    static DATA: Data = Data::new();
}

/// A fixture the stories file imports, read as `T`.
fn fixture<T: DeserializeOwned>(props: &Props, name: &str) -> T {
    let value = DATA
        .with(|data| data.fixture(&format!("setup/setup#/{name}")))
        .expect("the setup fixtures are exported");
    Props::new(&value, props.scope().clone()).de::<T>()
}

/// What the story writes that keeps nothing, written as the export writes it (`$element`, `$fixture`, `$fn`), drawn
/// by the tree under `key`.
fn drawn(props: &Props, key: &str, written: Json) -> Vec<AnyElement> {
    let raw: Value = serde_json::from_value(written).expect("a value as the export writes one");
    let value = DATA
        .with(|data| Resolver::fixtures(data).value(&raw))
        .expect("what the story writes resolves");
    Node::flatten(&value, &props.scope().child(key))
        .into_iter()
        .map(IntoElement::into_any_element)
        .collect()
}

/// The first thing [`drawn`] draws.
fn one(props: &Props, key: &str, written: Json) -> AnyElement {
    drawn(props, key, written)
        .into_iter()
        .next()
        .unwrap_or_else(|| div().into_any_element())
}

fn mock(name: &str) -> Json {
    json!({ "$fn": name, "mock": true })
}

fn icon(name: &str, size: f32) -> Json {
    json!({
        "$element": "Icon", "module": "src/foundations/Icon/Icon.tsx", "display": "inline", "placing": "flex: none",
        "props": { "name": name, "size": size },
    })
}

fn logo(size: f32) -> Json {
    json!({
        "$element": "Logo", "module": "src/foundations/Logo/Logo.tsx", "display": "inline", "placing": "flex: none",
        "props": { "size": size },
    })
}

/// A picture for the app icon: the mark on a ground, filling whatever holds it.
fn ground(background: &str, color: &str) -> Json {
    json!({
        "$element": "span",
        "props": {
            "style": {
                "display": "grid", "placeItems": "center", "width": "100%", "height": "100%",
                "boxSizing": "border-box", "borderRadius": "23%", "background": background, "color": color,
                "scale": "0.8",
            },
            "children": logo(30.),
        },
    })
}

/// The app icon's grounds: each its value, its title and its picture.
fn icons() -> [(&'static str, &'static str, Json); 3] {
    [
        ("cobalt", "Cobalt", ground("var(--live)", "#f4f1e8")),
        ("paper", "Paper", ground("#f4f1e8", "var(--t-1)")),
        ("ink", "Ink", ground("var(--t-1)", "#f4f1e8")),
    ]
}

/// A module's picture is its own size: the icon at 36.
fn small(picture: Json) -> Json {
    json!({
        "$element": "span",
        "props": { "style": { "display": "block", "width": 36, "height": 36 }, "children": picture },
    })
}

fn needs() -> Json {
    json!([
        { "$element": "b", "props": { "children": "2 need you" } },
        { "$element": "span", "props": { "children": "Kestrel · Publish to npm asks to run npm publish" } },
        { "$element": "span", "props": { "children": "Halyard · Retry the checkout call is ready" } },
    ])
}

/// Stand-ins for what the app puts in the screen: the home layer's sheet and island.
fn sheet() -> Json {
    json!({
        "$element": "div",
        "props": {
            "style": {
                "display": "grid", "gap": 8, "padding": 14, "borderRadius": 12, "background": "var(--paper)",
                "fontSize": 12,
            },
            "children": needs(),
        },
    })
}

fn island() -> Json {
    json!({
        "$element": "div",
        "props": {
            "style": {
                "width": 380, "margin": "0 auto", "padding": "8px 14px 14px", "borderRadius": "0 0 22px 22px",
                "background": "#000", "color": "#fff", "fontSize": 12,
            },
            "children": {
                "$element": "div",
                "props": { "style": { "display": "grid", "gap": 8, "marginTop": 30 }, "children": needs() },
            },
        },
    })
}

fn menu_mark() -> Json {
    json!({ "$element": "Fragment", "props": { "children": [logo(12.), "2"] } })
}

fn edge_scene(scene: Json) -> Json {
    json!({
        "$element": "EdgeScene", "module": PREFERENCES, "display": "block", "placing": "width: 100%",
        "props": scene,
    })
}

fn edge_mini(spot: &str, scale: Option<f32>) -> Json {
    let mut props = json!({ "spot": spot });
    if let Some(scale) = scale {
        props["scale"] = json!(scale);
    }
    // Zoomed, it is as wide as the zoom makes it, not the module's own 58.
    let placing = match scale {
        Some(_) => "flex: none",
        None => "flex: none; width: 58px",
    };
    json!({
        "$element": "EdgeMini", "module": "src/setup/EdgeMini/EdgeMini.tsx", "display": "block",
        "placing": placing, "props": props,
    })
}

/// Where it shows on a system: its spot, in a word for its module, and, where there is nothing to choose, in full for
/// its page (its title, its note, and why).
struct Where {
    spot: &'static str,
    word: &'static str,
    page: Option<(&'static str, &'static str, Option<&'static str>)>,
}

fn where_on(system: &str, island: bool) -> Where {
    match system {
        "mac" => Where {
            spot: "menuBar",
            word: "Menu bar",
            page: Some((
                "In the menu bar",
                "Click Althar’s mark to see what needs you and what runs.",
                Some("This Mac’s screen has no notch, so Althar shows in the menu bar."),
            )),
        },
        "windows" => Where {
            spot: "windowsTray",
            word: "System tray",
            page: Some((
                "In the system tray",
                "Click Althar’s mark beside the clock to see what needs you and what runs.",
                Some(
                    "Windows may tuck it under the ^ beside the clock. Drag it onto the taskbar to keep it in sight.",
                ),
            )),
        },
        "linux" => Where {
            spot: "linuxTray",
            word: "System tray",
            page: Some((
                "In the system tray",
                "Click Althar’s mark to see what needs you and what runs.",
                Some("Where the desktop has no tray, Althar shows only in its window."),
            )),
        },
        "trayless" => Where {
            spot: "windowOnly",
            word: "No tray",
            page: Some((
                "Only in Althar’s window",
                "This desktop has no system tray, so Althar shows only in its own window.",
                None,
            )),
        },
        _ if island => Where {
            spot: "island",
            word: "Round the notch",
            page: None,
        },
        _ => Where {
            spot: "menuBesideNotch",
            word: "Menu bar",
            page: None,
        },
    }
}

/// What the story keeps under `name`, and what sets it.
fn keep<T: Clone + 'static>(
    props: &Props,
    name: &'static str,
    first: T,
    window: &mut Window,
    cx: &mut App,
) -> (T, Entity<T>) {
    let state = window.use_keyed_state((props.id(), name), cx, |_, _| first);
    (state.read(cx).clone(), state)
}

fn set<T: 'static>(state: &Entity<T>, next: T, cx: &mut App) {
    state.update(cx, |kept, cx| {
        *kept = next;
        cx.notify();
    });
}

fn place(column: (u32, u32), row: (u32, u32)) -> Option<ControlPlace> {
    Some(ControlPlace {
        column,
        row: Some(row),
    })
}

/// The Agents module's name, with what it holds, as the web's button is named by its contents.
fn agents_name(agents: &[AgentGlance]) -> String {
    let mut name = String::from("Agents 7 accounts");
    for agent in agents {
        name.push(' ');
        name.push_str(&agent.said());
    }
    name
}

fn hosts_name(marks: &[MarkGlance]) -> String {
    let mut name = String::from("Code hosts and trackers");
    for mark in marks {
        name.push(' ');
        name.push_str(&mark.said());
    }
    name.push(' ');
    name.push_str(&ControlLine::said(
        Some(ControlTone::Yours),
        "Linear signed out",
    ));
    name
}

fn settings(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let sub = |part: &'static str| (id.clone(), part);
    let system = props.str("system").unwrap_or("notch").to_owned();
    let start: SharedString = props.str("start").unwrap_or("all").to_owned().into();
    let credit_at_first = props.get::<bool>("credit").unwrap_or(true);

    let (open, open_state) = keep(props, "open", start, window, cx);
    let (agent, agent_state) = keep(props, "agent", SharedString::from("codex"), window, cx);
    let (chosen_icon, icon_state) = keep(props, "icon", SharedString::from("cobalt"), window, cx);
    let (awake, awake_state) = keep(props, "awake", true, window, cx);
    let (notify, notify_state) = keep(props, "notify", true, window, cx);
    let (credit, credit_state) = keep(props, "credit", credit_at_first, window, cx);
    let (at, place_state) = keep(props, "place", SharedString::from("island"), window, cx);

    let icons = icons();
    let chosen = icons
        .iter()
        .find(|(value, _, _)| *value == &*chosen_icon)
        .unwrap_or(&icons[0]);
    let chosen = (chosen.1, chosen.2.clone());
    let place_on = where_on(&system, &*at == "island");
    // Only a Mac has a Dock to give the app an icon in.
    let dock = matches!(&*system, "notch" | "mac");
    let opens = |to: &'static str| {
        let open = open_state.clone();
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            set(&open, SharedString::from(to), cx)
        }
    };
    let back = || opens("all");

    let width = match &*open {
        "agents" => 720.,
        "hosts" => 800.,
        "connect" => 480.,
        "coauthor" | "edge" => 600.,
        _ => 440.,
    };
    let mut center = ControlCenter::new(
        id.clone(),
        IconButton::new(sub("trigger"), IconName::Gear, "Settings"),
    )
    .default_open(true)
    .width(width)
    .holding(props.bool("holding"))
    .on_escape_key_down({
        let open = open_state.clone();
        move |key, _, cx| {
            // Escape steps back out of an opened module, or a walk in back to its list, before it closes the panel.
            let now = open.read(cx).clone();
            if &*now == "all" {
                return;
            }
            key.prevent_default();
            let to = if &*now == "connect" { "hosts" } else { "all" };
            set(&open, SharedString::from(to), cx);
        }
    });
    if let Some(on) = props.handler("onOpenChange") {
        center = center.on_open_change(move |open, _, _| on.call(open));
    }

    let children: Vec<AnyElement> = match &*open {
        "agents" => {
            let tabs: Vec<AgentTab> = fixture(props, "AGENT_TABS");
            let tab = tabs.iter().position(|tab| tab.id == agent);
            let mut detail = ControlDetail::new(sub("agents-detail"), "Agents")
                .aside("3 agents · 7 accounts")
                .beside(one(
                    props,
                    "agents-list",
                    json!({
                        "$element": "AgentTabList", "module": "src/setup/AgentTabs/AgentTabs.tsx", "display": "flex",
                        "props": { "label": "Agents", "agents": { "$fixture": "setup/setup#/AGENT_TABS" } },
                    }),
                ))
                .on_back(back());
            if let Some(tab) = tab {
                let name = tabs[tab].name.to_string();
                detail = detail.children(drawn(
                    props,
                    "agents-panel",
                    json!({
                        "$element": "AgentTabPanel", "module": "src/setup/AgentTabs/AgentTabs.tsx", "display": "grid",
                        "props": {
                            "agent": { "$fixture": format!("setup/setup#/AGENT_TABS/{tab}") },
                            "aside": {
                                "$element": "ModelSwitches", "module": "src/setup/ModelSwitches/ModelSwitches.tsx",
                                "display": "grid", "placing": "min-width: 0",
                                "props": {
                                    "agent": name, "models": { "$fixture": "setup/setup#/CODEX_MODELS" },
                                    "off": ["gpt-5-mini"], "onChange": mock("onChange"),
                                },
                            },
                            "children": {
                                "$element": "Accounts", "module": "src/setup/Accounts/Accounts.tsx",
                                "display": "grid", "placing": "min-width: 0",
                                "props": {
                                    "agent": name, "accounts": { "$fixture": "setup/setup#/ACCOUNTS" },
                                    "onSignIn": mock("onSignIn"), "onAdd": mock("onAdd"),
                                },
                            },
                        },
                    }),
                ));
            }
            vec![
                AgentTabs::new(agent, [detail.into_any_element()])
                    .on_value_change(move |next, _, cx| set(&agent_state, next, cx))
                    .into_any_element(),
            ]
        }
        "hosts" => {
            let open = open_state.clone();
            let connections = Connections::new(
                sub("connections"),
                "Code hosts and trackers",
                fixture::<Vec<ServiceOption>>(props, "SERVICES"),
                fixture::<Vec<ServiceConnection>>(props, "CONNECTED"),
            )
            .on_connect(move |_, _, cx| set(&open, SharedString::from("connect"), cx))
            .on_sign_in_again(|_, _, _| {})
            .on_add_server(|_, _, _| {})
            .on_disconnect(|_, _, _| {});
            vec![
                ControlDetail::new(sub("hosts-detail"), "Code hosts and trackers")
                    .aside("2 connected")
                    .on_back(back())
                    .child(ControlPart::sheet().child(connections))
                    .into_any_element(),
            ]
        }
        "coauthor" => {
            let (turn, turned) = (credit_state.clone(), credit_state.clone());
            let commit: CoAuthorCommit = fixture(props, "CO_AUTHOR_COMMIT");
            let trailer: SharedString = fixture(props, "CO_AUTHOR_TRAILER");
            vec![
                ControlDetail::new(sub("coauthor-detail"), "Althar as co-author")
                    // An inline-block, as wide as it is where the head's end holds it.
                    .aside(
                        div().flex().flex_none().w(px(30.)).child(
                            Switch::new(sub("coauthor-switch"), credit)
                                .label("Althar as co-author")
                                .on_change(move |on, _, cx| set(&turn, on, cx)),
                        ),
                    )
                    .on_back(back())
                    .child(
                        ControlPart::sheet().child(
                            CoAuthor::new(sub("coauthor"), credit, trailer, "dana-k", commit)
                                .on_change(move |on, _, cx| set(&turned, on, cx)),
                        ),
                    )
                    .into_any_element(),
            ]
        }
        "edge" => {
            let mut page = ControlPart::sheet().children(drawn(
                props,
                "edge-says",
                json!({
                    "$element": "p",
                    "props": {
                        "children": "Where what needs you shows",
                        "style": { "margin": 0, "fontSize": 12, "color": "var(--t-3)" },
                    },
                }),
            ));
            page = match place_on.page {
                Some((title, note, why)) => {
                    let mut here = json!({
                        "title": title,
                        "note": note,
                        "picture": match &*system {
                            "mac" => edge_scene(json!({ "menuItem": menu_mark(), "sheet": sheet() })),
                            _ => edge_mini(place_on.spot, Some(2.6)),
                        },
                    });
                    if let Some(why) = why {
                        here["why"] = json!(why);
                    }
                    page.children(drawn(
                        props,
                        "edge-here",
                        json!({ "$element": "EdgeHere", "module": PREFERENCES, "display": "flex", "props": here }),
                    ))
                }
                None => page.child(
                    EdgePlaces::new(
                        sub("edge-places"),
                        "In other apps",
                        vec![
                            EdgePlaceOption::new(
                                "island",
                                "Round the notch",
                                one(
                                    props,
                                    "edge-island",
                                    edge_scene(json!({ "notch": true, "top": island(), "height": 260 })),
                                ),
                            )
                            .note("Point at it to see what needs you and what runs."),
                            EdgePlaceOption::new(
                                "menu",
                                "In the menu bar",
                                one(
                                    props,
                                    "edge-menu",
                                    edge_scene(json!({
                                        "menuItem": menu_mark(), "sheet": sheet(), "height": 260,
                                    })),
                                ),
                            )
                            .note("Click Althar’s mark to see what needs you and what runs."),
                        ],
                        Some(at),
                    )
                    .on_change(move |next, _, cx| set(&place_state, next, cx)),
                ),
            };
            vec![
                ControlDetail::new(sub("edge-detail"), "In other apps")
                    .on_back(back())
                    .child(page)
                    .into_any_element(),
            ]
        }
        "connect" => vec![
            ControlDetail::new(sub("connect-detail"), "GitHub")
                .aside("For Kestrel")
                .on_back(opens("hosts"))
                .back("Back to code hosts and trackers")
                .child(ControlPart::sheet().children(drawn(
                    props,
                    "connect-card",
                    json!({
                        "$element": "ConnectCard", "module": "src/setup/ConnectCard/ConnectCard.tsx",
                        "display": "grid",
                        "props": {
                            "brand": "github",
                            "title": "Connect GitHub",
                            "line": "For Kestrel: northwind/kestrel-api and northwind/kestrel-web",
                            "foot": "Kept encrypted on this Mac. Agents never get it; they reach GitHub through Althar.",
                            "children": {
                                "$element": "ConnectWays", "module": "src/setup/ConnectCard/ConnectCard.tsx",
                                "display": "grid",
                                "props": {
                                    "label": "Ways to connect GitHub",
                                    "ways": [
                                        {
                                            "id": "gh", "title": "Use gh’s sign-in",
                                            "line": "Signed in as balazs on this Mac", "icon": "terminal",
                                        },
                                        {
                                            "id": "token", "title": "Make a token",
                                            "line": "On GitHub’s token page, opened filled in", "icon": "lock",
                                        },
                                    ],
                                    "onChoose": mock("onChoose"),
                                },
                            },
                        },
                    }),
                )))
                .into_any_element(),
        ],
        "awake" => vec![
            ControlDetail::new(sub("awake-detail"), "Keep awake")
                .on_back(back())
                .child(ControlPart::sheet().child("While work runs, this Mac stays awake."))
                .into_any_element(),
        ],
        "icon" => {
            let options = icons
                .iter()
                .map(|(value, title, picture)| {
                    ChoiceOption::new(*value, *title).picture(one(
                        props,
                        &format!("icon-{value}"),
                        picture.clone(),
                    ))
                })
                .collect();
            vec![
                ControlDetail::new(sub("icon-detail"), "App icon")
                    .on_back(back())
                    .child(
                        ControlPart::sheet()
                            .children(drawn(
                                props,
                                "icon-dock",
                                json!({
                                    "$element": "DockPreview", "module": CENTER, "display": "grid",
                                    "props": { "name": chosen.0, "picture": chosen.1 },
                                }),
                            ))
                            .child(
                                Choices::new(sub("icon-choices"), options, Some(chosen_icon))
                                    .label("App icon")
                                    .layout(ChoicesLayout::Tiles)
                                    .on_change(move |next, _, cx| set(&icon_state, next, cx)),
                            ),
                    )
                    .into_any_element(),
            ]
        }
        _ => {
            let agents: Vec<AgentGlance> = fixture(props, "AGENT_GLANCES");
            let marks: Vec<MarkGlance> = fixture(props, "MARK_GLANCES");
            let mut grid = ControlGrid::new()
                .row(28.)
                .child(
                    ControlToggle::new(
                        sub("awake"),
                        "Keep awake",
                        awake,
                        one(props, "awake-glyph", icon("cup", 16.)),
                    )
                    .line(if awake { "While work runs" } else { "Off" })
                    .opens_name(format!(
                        "Keep awake {}",
                        if awake { "While work runs" } else { "Off" }
                    ))
                    .on_change(move |on, _, cx| set(&awake_state, on, cx))
                    .on_open(opens("awake"))
                    .place(place((1, 3), (1, 3))),
                )
                .child(
                    ControlToggle::new(
                        sub("notify"),
                        "Notifications",
                        notify,
                        one(props, "notify-glyph", icon("bell", 16.)),
                    )
                    .line(if notify { "With sound" } else { "Off" })
                    .on_change(move |on, _, cx| set(&notify_state, on, cx))
                    .place(place((3, 5), (1, 3))),
                )
                .child(
                    ControlModule::new(sub("agents"), "Agents")
                        .name(agents_name(&agents))
                        .aside("7 accounts")
                        .on_click(opens("agents"))
                        .place(place((1, 3), (3, 9)))
                        .children(drawn(
                            props,
                            "agents-glance",
                            json!({
                                "$element": "ControlAgents", "module": CENTER, "display": "grid",
                                "placing": "flex: 1",
                                "props": { "agents": { "$fixture": "setup/setup#/AGENT_GLANCES" } },
                            }),
                        )),
                )
                .child(
                    ControlModule::new(sub("hosts"), "Code hosts and trackers")
                        .name(hosts_name(&marks))
                        .on_click(opens("hosts"))
                        .place(place((3, 4), (3, 9)))
                        // The module's own children, as they are on the web: its line wraps in what the module
                        // leaves it.
                        .child(ControlMarks::new(marks))
                        .child(ControlLine::new(Some(ControlTone::Yours)).words("Linear signed out")),
                )
                .child(
                    ControlPicture::new(
                        sub("edge"),
                        "In other apps",
                        place_on.word,
                        one(props, "edge-mini", edge_mini(place_on.spot, None)),
                    )
                    .on_click(opens("edge"))
                    .place(place((4, 5), if dock { (3, 6) } else { (3, 9) })),
                );
            if dock {
                grid = grid.child(
                    ControlPicture::new(
                        sub("icon"),
                        "App icon",
                        chosen.0,
                        one(props, "icon-small", small(chosen.1)),
                    )
                    .on_click(opens("icon"))
                    .place(place((4, 5), (6, 9))),
                );
            }
            // The foot's own flex lays these out, so each is its child as it is on the web: a link's margins (`auto`
            // before the first, 2px between two) are the foot's to read.
            let foot = ControlPart::foot()
                .child(AppVersion::new(
                    sub("version"),
                    AppVersionProps {
                        version: "0.1.0".into(),
                        notes: Some("https://github.com/AltharIDE/althar/releases/tag/v0.1.0".into()),
                    },
                ))
                .child(LinkButton::new(sub("report"), "Report a problem"))
                .child(
                    ControlLink::new(
                        sub("usage-link"),
                        "Usage data",
                        one(props, "usage-picture", icon("load", 13.)),
                    )
                    .on_click(|_, _, _| {}),
                )
                // A link after a link stands 2px after it (`.link + .link`), where the first takes the row's end.
                .child(div().flex().ml(px(2.)).child(
                    ControlLink::new(
                        sub("coauthor-link"),
                        "Co-author",
                        one(
                            props,
                            "coauthor-face",
                            json!({
                                "$element": "CoAuthorFace", "module": "src/setup/CoAuthor/CoAuthor.tsx",
                                "display": "grid", "placing": "flex: none; width: 16px",
                                "props": { "size": 16 },
                            }),
                        ),
                    )
                    .off(!credit)
                    .on_click(opens("coauthor")),
                ));
            vec![grid.into_any_element(), foot.into_any_element()]
        }
    };
    center.children(children).into_any_element()
}
