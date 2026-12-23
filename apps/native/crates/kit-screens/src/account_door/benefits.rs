//! `screens/AccountDoor/CloudBenefits`: why sign in: what an Althar account brings, each drawn as it will work, in the
//! app's own marks: this computer reached from a phone, a workspace Althar runs, tasks in sandboxes of their own, and a
//! team on one project. The phone and the team are Coming next's own pictures; the workspace and the sandboxes are drawn
//! here the same way, on its dotted table. Decoration to assistive technology: each tile's words say it.

use althar_kit::{
    css::{El, el},
    foundations::{Brand, BrandMark, Icon, IconName},
    primitives::LiveDot,
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, Role, StatefulInteractiveElement as _, Window, div,
};

use super::STYLES;
use crate::coming_next::{RoadmapPicture, picture};
use crate::whats_new::{listed, sub};

/// Four across where there is room, or two by two; `narrow`, the pictures are smaller still (`@container`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout {
    Row,
    Grid { narrow: bool },
}

fn bold(said: &'static str) -> El {
    El::new().tag("b").text(said)
}

fn icon(name: IconName, size: f32) -> El {
    El::new().tag("svg").styling(Icon::new(name).size(size))
}

fn brand(brand: Brand) -> El {
    El::new()
        .tag("svg")
        .styling(BrandMark::new(brand).size(11.))
}

fn name(said: &'static str) -> El {
    el(&STYLES, "drawName").tag("span").text(said)
}

fn card(mark: IconName, title: &'static str, end: El, rows: [El; 3]) -> El {
    el(&STYLES, "drawCard")
        .child(
            el(&STYLES, "drawHead")
                .child(el(&STYLES, "drawMark").tag("span").child(icon(mark, 12.)))
                .child(bold(title))
                .child(end),
        )
        .child(el(&STYLES, "drawRows").tag("ul").children(rows))
}

/// A workspace Althar runs: online, its projects at work while every laptop is shut.
fn home(id: &ElementId) -> El {
    let t = &words().kit.screens.cloud_benefits_pictures;
    let project = |ink: &'static str, said: &'static str, running: f64| {
        El::new()
            .tag("li")
            .child(el(&STYLES, "drawProject").tag("i").style("background", ink))
            .child(name(said))
            // The web loads this module after the pictures', whose `.frame code` would else set its size and ink.
            .child(
                El::new()
                    .tag("code")
                    .style("font-size", "10.5px")
                    .style("color", "var(--t-3)")
                    .text(t.running(running)),
            )
    };
    let online = el(&STYLES, "drawEnd")
        .tag("span")
        .element(LiveDot::new(sub(id, "online")))
        .text(format!(" {}", t.online));
    let rows = [
        project("var(--project-teal)", "api", 3.),
        project("var(--project-clay)", "web", 1.),
        El::new()
            .tag("li")
            .child(icon(IconName::Cloud, 11.))
            .child(name(t.region)),
    ];
    card(IconName::Home, t.home, online, rows)
}

/// Tasks running in Althar Cloud, each in a sandbox of its own, while the laptop sleeps.
fn sandboxes(id: &ElementId) -> El {
    let t = &words().kit.screens.cloud_benefits_pictures;
    let task = |live: &'static str, by: Brand, said: &'static str| {
        El::new()
            .tag("li")
            .child(brand(by))
            .child(name(said))
            .element(LiveDot::new(sub(id, live)))
    };
    let asleep = el(&STYLES, "drawEnd")
        .tag("span")
        .child(icon(IconName::Computer, 11.))
        .text(format!(" {}", t.asleep));
    let rows = [
        task("refunds", Brand::ClaudeCode, t.refunds),
        task("webhooks", Brand::Codex, t.webhooks),
        task("checkout", Brand::ClaudeCode, t.checkout),
    ];
    card(IconName::Cloud, t.cloud, asleep, rows)
}

/// What an account brings, a drawn tile each.
pub(super) fn benefits(id: &ElementId, layout: Layout, window: &Window, cx: &App) -> El {
    let screens = &words().kit.screens;
    let (t, offered) = (&screens.cloud_benefits, &screens.cloud_benefits_offered);
    // Coming next's drawings are made for a larger card: drawn smaller here.
    let near = match layout {
        Layout::Grid { narrow: false } => 0.76,
        _ => 0.64,
    };
    let id = &sub(id, "benefits");
    let anywhere = sub(id, "anywhere");
    let teams = sub(id, "teams");
    let (homes, tasks) = (sub(id, "workspaces"), sub(id, "sandboxes"));
    let framed = |scene, id: &ElementId| picture::framed(scene, id, near);
    let tiles = [
        (
            picture::drawn(RoadmapPicture::Phone, &anywhere, near, window, cx),
            &anywhere,
            Some(offered.anywhere.now),
            offered.anywhere.title,
            offered.anywhere.line,
        ),
        (
            framed(home(&homes), &homes),
            &homes,
            None,
            offered.workspaces.title,
            offered.workspaces.line,
        ),
        (
            framed(sandboxes(&tasks), &tasks),
            &tasks,
            None,
            offered.sandboxes.title,
            offered.sandboxes.line,
        ),
        (
            picture::drawn(RoadmapPicture::Team, &teams, near, window, cx),
            &teams,
            None,
            offered.teams.title,
            offered.teams.line,
        ),
    ];
    let tiles = tiles.map(|(drawn, id, now, title, line)| {
        let stage = el(&STYLES, "benefitStage").tag("span");
        let stage = match now {
            Some(now) => stage
                .class(&STYLES, "benefitNow")
                .child(icon(IconName::Check, 11.))
                .text(now),
            None => stage.text(t.soon),
        };
        listed(el(&STYLES, "benefit"), sub(id, "tile"), "li")
            .child(
                el(&STYLES, "benefitPicture").child(
                    // As above: the frame's own height would else stand.
                    drawn
                        .class(&STYLES, "benefitFrame")
                        .style("height", "100%")
                        .style("min-height", "0"),
                ),
            )
            .child(
                el(&STYLES, "benefitWords")
                    .child(stage)
                    .child(el(&STYLES, "benefitTitle").tag("span").text(title))
                    .child(el(&STYLES, "benefitLine").tag("span").text(line)),
            )
    });
    el(&STYLES, "benefits")
        .tag("ul")
        .when(matches!(layout, Layout::Grid { .. }), |list| {
            list.class(&STYLES, "benefitsGrid")
        })
        .on(div().id(id.clone()).role(Role::List).aria_label(t.label))
        .observed()
        .children(tiles)
}
