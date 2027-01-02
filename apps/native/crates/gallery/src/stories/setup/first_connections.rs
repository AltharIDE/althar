//! `setup/FirstConnections`: a new project's card for its code host and tracker, and its walk in.

use althar_kit::{
    css::El,
    foundations::{Brand, IconName},
    primitives::LinkButton,
};
use althar_kit_setup::{
    ConnectActions, ConnectAlign, ConnectCard, ConnectCardAlign, ConnectWayOption, ConnectWays,
    FirstConnections, FirstConnectionsCantPush, FirstConnectionsHost, FirstConnectionsRow,
    FirstConnectionsService,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};
use std::rc::Rc;

use super::connect_parts::rich;
use crate::tree::{Props, Registry};

const CARD: &str = "src/setup/FirstConnections/FirstConnections.tsx";

const STORIES: &str = "src/setup/FirstConnections/FirstConnections.stories.tsx";

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

pub fn register(registry: &mut Registry) {
    registry.component(CARD, "FirstConnections", first_connections);
    registry.local(STORIES, "Walks", walks);
}

/// `Walks`: as the app keeps it, Connect opens the walk in and Back goes back to the rows.
fn walks(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let walking = window.use_keyed_state((props.id(), "walking"), cx, |_, _| true);
    let open = walking.clone();
    let connected: Then = Rc::new(move |_, cx| {
        open.update(cx, |walking, cx| {
            *walking = true;
            cx.notify();
        })
    });
    let walk = (*walking.read(cx)).then(|| {
        let back = walking.clone();
        walk_in(props, move |cx| {
            back.update(cx, |walking, cx| {
                *walking = false;
                cx.notify();
            })
        })
    });
    card_of(props, walk, Some(connected))
}

/// `walkIn`: GitHub's walk in, as the app sets it in the card: from the card's left edge, Back on it too.
fn walk_in(props: &Props, on_back: impl Fn(&mut App) + 'static) -> AnyElement {
    let ways = vec![
        ConnectWayOption {
            id: "gh".into(),
            title: "Use gh’s sign-in".into(),
            line: "Signed in as balazs on this Mac".into(),
            brand: None,
            icon: Some(IconName::Terminal),
        },
        ConnectWayOption {
            id: "token".into(),
            title: "Make a token".into(),
            line: "On GitHub’s token page, opened filled in".into(),
            brand: None,
            icon: Some(IconName::Lock),
        },
    ];
    let id = props.id();
    let card = ConnectCard::new((id.clone(), "connect"), "Connect GitHub")
        .brand(Brand::GitHub)
        .line("For kestrel: northwind/kestrel")
        .foot("Kept encrypted on this Mac")
        .align(ConnectCardAlign::Start)
        .children([
            ConnectWays::new((id.clone(), "ways"), "Ways to connect GitHub", ways)
                .into_any_element(),
            ConnectActions::new((id.clone(), "actions"))
                .align(ConnectAlign::Start)
                .child(LinkButton::new(
                    (id.clone(), "company"),
                    "On a company’s own server",
                ))
                .into_any_element(),
        ]);
    El::new()
        .style("display", "grid")
        .style("justify-items", "start")
        .style("gap", "14px")
        .style("padding-bottom", "8px")
        .child(El::new().style("justify-self", "stretch").element(card))
        .element(LinkButton::new((id, "back"), "Back").on_click(move |_, _, cx| on_back(cx)))
        .into_any_element()
}

fn first_connections(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    card_of(props, props.node("walk"), None)
}

/// The card from the story's args, with the walk it is given, and what `Connect` also does there.
fn card_of(props: &Props, walk: Option<AnyElement>, connected: Option<Then>) -> AnyElement {
    let mut card = FirstConnections::new(props.id());
    if let Some(host) = props.get::<FirstConnectionsHost>("host") {
        card = card.host(host);
    }
    card = card
        .hosts(
            props
                .get::<Vec<FirstConnectionsService>>("hosts")
                .unwrap_or_default(),
        )
        .trackers(
            props
                .get::<Vec<FirstConnectionsService>>("trackers")
                .unwrap_or_default(),
        );
    let cant_push = props
        .list("cantPush")
        .into_iter()
        .filter_map(|one| {
            let heard = one.handler("onConnectAgain");
            Some(FirstConnectionsCantPush {
                id: one.text("id"),
                service: one.get("service")?,
                names: one.get::<Vec<SharedString>>("names").unwrap_or_default(),
                why: one.text("why"),
                // The story's `() => onConnect('github')`.
                on_connect_again: Some({
                    let (connect, service) = (props.handler("onConnect"), one.text("id"));
                    Rc::new(move |_: &mut Window, _: &mut App| {
                        if let Some(heard) = &heard {
                            heard.call(());
                        }
                        if let Some(connect) = &connect {
                            connect.call(service.to_string());
                        }
                    }) as _
                }),
            })
        })
        .collect();
    card = card.cant_push(cant_push);
    let rows = props
        .list("rows")
        .into_iter()
        .map(|row| FirstConnectionsRow {
            id: row.text("id"),
            mark: row
                .node("mark")
                .unwrap_or_else(|| gpui_kit::div().into_any_element()),
            name: row.text("name"),
            note: rich(&row, "note"),
            end: row.node("end"),
        })
        .collect();
    card = card.rows(rows);
    if let Some(heard) = props.handler("onConnect") {
        card = card.on_connect(move |service, window, cx| {
            heard.call(service.to_string());
            if let Some(connected) = &connected {
                connected(window, cx);
            }
        });
    }
    if let Some(heard) = props.handler("onHide") {
        card = card.on_hide(move |_, _| heard.call(()));
    }
    if let Some(walk) = walk {
        card = card.walk(walk);
    }
    card.into_any_element()
}
