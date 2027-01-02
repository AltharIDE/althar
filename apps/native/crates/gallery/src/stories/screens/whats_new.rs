//! `screens/WhatsNew`: the page after an update, and its lead's picture.

use std::rc::Rc;

use althar_kit_screens::{FeatureWay, WhatsNew, WhatsNewFeature, WhatsNewLead, YourWorkers};
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/screens/WhatsNew/WhatsNew.tsx", "WhatsNew", whats_new);
    registry.component(
        "src/screens/WhatsNew/YourWorkers.tsx",
        "YourWorkers",
        your_workers,
    );
}

fn your_workers(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut picture = props.placed(YourWorkers::new(props.id()));
    if let Some(at) = props.f32("at") {
        picture = picture.at(at);
    }
    picture.into_any_element()
}

fn whats_new(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let release = props.at("release").expect("a release").de();
    let lead = props.at("lead").expect("a lead");
    let picture = lead
        .at("picture")
        .and_then(|picture| Some((picture.text("title"), picture.node("drawing")?)));
    let lead = WhatsNewLead {
        title: lead.text("title"),
        why: lead.text("why"),
        picture,
    };
    let features = props.list("features").into_iter().map(|feature| {
        let mut one: WhatsNewFeature = feature.de();
        one.way = feature.at("way").map(|way| {
            let press = way.handler("onPress");
            FeatureWay {
                label: way.text("label"),
                on_press: Rc::new(move |_, _| {
                    if let Some(press) = &press {
                        press.call(());
                    }
                }),
            }
        });
        one
    });
    let mut page = WhatsNew::new(props.id(), release, lead)
        .from(props.get("from"))
        .features(features.collect())
        .also(props.get("also").unwrap_or_default())
        .better(props.get("better").unwrap_or_default())
        .follow(props.get("follow").unwrap_or_default())
        .releases(props.get("releases").unwrap_or_default());
    if let Some(more) = props.at("more") {
        page = page.more(
            more.text("href"),
            more.get::<SharedString>("from").unwrap_or_default(),
        );
    }
    if let Some(coming) = props.handler("onComing") {
        page = page.on_coming(move |_, _| coming.call(()));
    }
    page.into_any_element()
}
