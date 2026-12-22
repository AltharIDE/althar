//! `screens/ComingNext/RoadmapPicture`: each coming thing, drawn as it will work, in the app's own marks and type: a
//! short loop that shows what changes (the installer's publisher, an event starting a task, an ask answered from a phone,
//! a lead trying the app it changed, a project's notes, a team on one project). Decoration to assistive technology: the
//! card's words say it. With motion reduced, each stands on how it ends.
//!
//! What the engine doesn't draw is drawn here: the frame's dots and the wires' dashes, tiled gradients; and `zoom`, which
//! lays out the lead's picture larger: here it is laid out as it is and painted larger about its middle, which is the same
//! picture where its frame has the room, and for the phone, taller than its frame, on a box as large as it is drawn.

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    foundations::{Brand, BrandMark, Icon, IconName, Logo, picture::Picture},
    primitives::LiveDot,
    theme::colour,
};
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, Hsla, IntoElement as _, Styled as _, canvas, fill, point,
    px, size,
};
use serde::Deserialize;

use crate::whats_new::{pictured_button, sub};

static STYLES: Module = Module::new("screens/ComingNext/RoadmapPicture.module.css");

/// The things on the roadmap the kit draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoadmapPicture {
    Installer,
    Trigger,
    Phone,
    Simulator,
    Knowledge,
    Team,
}

/// Windows' mark, in the ink around it.
const WINDOWS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="11" height="11"><path fill="currentColor" d="M3 3h8.5v8.5H3zM12.5 3H21v8.5h-8.5zM3 12.5h8.5V21H3zM12.5 12.5H21V21h-8.5z"/></svg>"#;

fn part(class: &'static str) -> El {
    el(&STYLES, class)
}

fn span(class: &'static str) -> El {
    el(&STYLES, class).tag("span")
}

fn bold(said: &'static str) -> El {
    El::new().tag("b").text(said)
}

fn said(words: impl Into<gpui_kit::SharedString>) -> El {
    El::new().tag("span").text(words)
}

fn icon(name: IconName, size: f32) -> El {
    El::new().tag("svg").styling(Icon::new(name).size(size))
}

fn brand(brand: Brand, size: f32) -> El {
    El::new()
        .tag("svg")
        .styling(BrandMark::new(brand).size(size))
}

fn logo(size: f32) -> El {
    El::new().tag("svg").styling(Logo::new().size(size))
}

/// Its place in a run that comes in one after another, `apart` seconds between them from `from`.
fn nth(one: El, i: usize, from: f32, apart: f32) -> El {
    one.style("--i", i.to_string())
        .style("animation-delay", format!("{}s", from + i as f32 * apart))
}

/// Windows signing: the installer, its publisher unknown, then Althar's, verified.
fn installer() -> El {
    let t = &words().kit.screens.roadmap_picture.installer;
    let mark = El::new()
        .tag("svg")
        .style("width", "11px")
        .style("height", "11px")
        .element(Picture::new(WINDOWS));
    part("installer").child(
        part("dialog")
            .child(part("dialogBar").child(mark).child(said(t.window)))
            .child(
                part("dialogBody").child(logo(30.)).child(
                    span("dialogWords")
                        .child(bold(t.title))
                        .child(said(t.everyone)),
                ),
            )
            .child(
                part("publisher")
                    .child(span("pubLabel").text(t.publisher))
                    .child(
                        span("pubStates")
                            .child(
                                span("unknown")
                                    .child(icon(IconName::Problem, 12.))
                                    .text(t.unknown),
                            )
                            .child(
                                span("verified")
                                    .child(icon(IconName::Lock, 12.))
                                    .text(t.verified),
                            ),
                    ),
            )
            .child(
                part("dialogFoot")
                    .child(pictured_button("button small quiet", t.cancel))
                    .child(pictured_button("button small ink", t.install)),
            )
            .child(span("seal").child(icon(IconName::Check, 14.))),
    )
}

/// A wire's dashes: `repeating-linear-gradient(var(--line-3) 0 3px, transparent 3px 6px)`.
fn dashes(cx: &App) -> AnyElement {
    let ink = colour(cx.theme().tokens.line_3);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut y = px(0.);
            while y < bounds.size.height {
                let long = px(3.).min(bounds.size.height - y);
                let at = bounds.origin + point(px(0.), y);
                window.paint_quad(fill(Bounds::new(at, size(bounds.size.width, long)), ink));
                y += px(6.);
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

/// Event-based automations: main goes red, the automation's rule takes it, a fix starts.
fn trigger(id: &ElementId, cx: &App) -> El {
    let t = &words().kit.screens.roadmap_picture.trigger;
    let wire = |class| {
        span("wire")
            .class(&STYLES, class)
            .element(dashes(cx))
            .child(El::new().tag("i"))
    };
    let node = |class| part("node").class(&STYLES, class);
    part("trigger")
        .child(
            node("event")
                .child(span("nodeMark").child(brand(Brand::GitHub, 14.)))
                .child(
                    span("nodeWords")
                        .child(bold(t.failed))
                        .child(El::new().tag("code").text("kestrel-api · test")),
                ),
        )
        .child(wire("wireA"))
        .child(
            node("rule")
                .child(
                    span("nodeMark")
                        .class(&STYLES, "ruleMark")
                        .child(icon(IconName::Automation, 14.)),
                )
                .child(span("nodeWords").child(bold(t.rule)).child(said(t.when))),
        )
        .child(wire("wireB"))
        .child(
            node("started")
                .child(span("nodeMark").child(brand(Brand::ClaudeCode, 14.)))
                .child(
                    span("nodeWords").child(bold(t.task)).child(
                        span("running")
                            .element(LiveDot::new(sub(id, "live")).pulse(true))
                            .text(t.running),
                    ),
                ),
        )
}

/// The mobile app: a task's ask comes to the phone, and is allowed there.
fn phone(id: &ElementId, near: f32) -> El {
    let t = &words().kit.screens.roadmap_picture.phone;
    let what = t.run("bun test src/refunds").into_iter();
    let what = what.fold(span("noticeWhat"), |line, part| match part {
        Part::Words(said) => line.text(said),
        Part::Item(command) => line.child(El::new().tag("code").text(command)),
    });
    let sized = |length: f32| format!("{}px", length * near);
    part("phoneScene")
        .style("width", sized(184.))
        .style("height", sized(300.))
        .style("margin-bottom", sized(-70.))
        .child(
            part("phone")
                .style("transform-origin", "0 0")
                .style("transform", format!("scale({near})"))
                .child(
                    part("phoneTop")
                        .child(said("14:02"))
                        .child(span("island"))
                        .child(span("bars")),
                )
                .child(
                    part("notice")
                        .child(
                            part("noticeHead")
                                .child(span("appIcon").child(logo(11.)))
                                .child(said("Althar"))
                                .child(span("noticeWhen").text(t.now)),
                        )
                        .child(bold(t.asks))
                        .child(what)
                        .child(
                            part("noticeWays")
                                .child(pictured_button("button small quiet", t.deny))
                                .child(
                                    span("press")
                                        .child(pictured_button("button small signal", t.allow)),
                                ),
                        ),
                )
                .child(
                    part("allowed")
                        .element(LiveDot::new(sub(id, "live")).pulse(true))
                        .child(
                            El::new()
                                .tag("span")
                                .child(bold(t.allowed))
                                .text(format!(" · {}", t.tests_running)),
                        ),
                )
                .child(span("homeBar")),
        )
}

/// Integrated simulators: the lead taps through the app it changed, and brings back what it saw.
fn simulator() -> El {
    let t = &words().kit.screens.roadmap_picture.simulator;
    let line = |price: &'static str| {
        span("cartLine")
            .child(El::new().tag("i"))
            .child(said(price))
    };
    let thread = part("thread")
        .child(
            part("said")
                .child(span("saidMark").child(brand(Brand::ClaudeCode, 12.)))
                .child(said(t.tried)),
        )
        .child(
            part("shot")
                .child(span("shotScreen").child(icon(IconName::Check, 12.)))
                .child(
                    span("shotWords")
                        .child(bold(t.paid))
                        .child(said(t.screenshot)),
                ),
        )
        .child(part("said2").text(t.result));
    let cart = part("cart")
        .child(span("cartTitle").text(t.cart))
        .child(line("€24.00"))
        .child(line("€18.00"))
        .child(span("cartTotal").child(said(t.total)).child(bold("€42.00")))
        .child(span("pay").text(t.pay).child(span("tap")));
    let paid = part("paid")
        .child(span("paidMark").child(icon(IconName::Check, 16.)))
        .child(bold(t.paid))
        .child(said("€42.00"));
    // The island last: it is over the screen (`z-index`).
    let device = part("device")
        .child(part("screen").child(cart).child(paid))
        .child(span("deviceIsland"));
    part("sim").child(thread).child(device)
}

/// The project knowledge store: what the project learned, each with its source, and every agent starting from it.
fn knowledge() -> El {
    let t = &words().kit.screens.roadmap_picture.knowledge;
    let notes = [
        (t.queue.what, t.queue.from, IconName::Pr),
        (t.bun.what, t.bun.from, IconName::File),
        (t.tokens.what, t.tokens.from, IconName::Session),
    ];
    let notes = notes
        .into_iter()
        .enumerate()
        .map(|(i, (what, from, mark))| {
            let note = El::new().tag("li").child(bold(what));
            nth(note, i, 0., 0.45).child(span("from").child(icon(mark, 11.)).text(from))
        });
    let readers = [Brand::ClaudeCode, Brand::Codex, Brand::GeminiCli];
    let readers = readers.into_iter().enumerate();
    let readers = readers.map(|(i, one)| nth(span("reader"), i, 0., 0.3).child(brand(one, 14.)));
    part("know")
        .child(part("notes").tag("ul").children(notes))
        .child(part("readers").children(readers))
}

/// Teams, in the cloud: a project shared, its people and a hosted agent at work on it.
fn team(id: &ElementId, near: f32) -> El {
    let t = &words().kit.screens.roadmap_picture.team;
    let face = |i| nth(span("face"), i, 0., 0.35);
    let people = ["AK", "MR", "JS"].into_iter().enumerate();
    let task = |i, owner: El, says| {
        let mut one = nth(El::new().tag("li"), i, 1.2, 0.3);
        // Under a `zoom` a hairline stays a pixel wide.
        if near < 1. && i < 2 {
            one = one.style("border-bottom-width", format!("{}px", 1. / near));
        }
        one.child(owner).child(span("teamTask").text(says))
    };
    let hosted = |of: El, size| {
        of.class(&STYLES, "hosted")
            .child(brand(Brand::ClaudeCode, size))
    };
    part("team")
        .child(
            part("teamHead")
                .child(span("projMark").text("m"))
                .child(bold("kestrel"))
                .child(
                    span("people")
                        .children(people.map(|(i, who)| face(i).text(who)))
                        .child(hosted(face(3), 11.)),
                ),
        )
        .child(
            part("teamTasks")
                .tag("ul")
                .child(
                    task(0, span("owner").text("AK"), t.refunds)
                        .element(LiveDot::new(sub(id, "live"))),
                )
                .child(
                    task(1, span("owner").text("MR"), t.webhooks)
                        .child(span("teamState").text(t.review)),
                )
                .child(
                    task(2, hosted(span("owner"), 10.), t.payouts).child(
                        span("teamState")
                            .child(icon(IconName::Globe, 11.))
                            .text(t.hosted),
                    ),
                ),
        )
}

/// The frame's dots: `radial-gradient(circle, var(--line-2) 1px, transparent 1.5px)` every 14px.
fn dots(cx: &App) -> AnyElement {
    let ink: Hsla = colour(cx.theme().tokens.line_2);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut y = px(7.);
            while y - px(1.25) < bounds.size.height {
                let mut x = px(7.);
                while x - px(1.25) < bounds.size.width {
                    let at = bounds.origin + point(x - px(1.25), y - px(1.25));
                    window.paint_quad(
                        fill(Bounds::new(at, size(px(2.5), px(2.5))), ink).corner_radii(px(1.25)),
                    );
                    x += px(14.);
                }
                y += px(14.);
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

/// A scene on the frame's dotted table, `near` times as large.
pub(crate) fn framed(scene: El, id: &ElementId, near: f32, cx: &App) -> El {
    part("frame")
        .id(id.clone())
        .attr("aria-hidden", "true")
        .element(dots(cx))
        .child(nearer(scene, near))
}

fn nearer(scene: El, near: f32) -> El {
    match near == 1. {
        true => scene,
        // About the frame's middle, whatever room it would take as it is.
        false => scene
            .style("position", "absolute")
            .style("left", "50%")
            .style("top", "50%")
            .style("transform", format!("translate(-50%, -50%) scale({near})")),
    }
}

/// A coming thing's picture, `near` times as large, filling the frame it's given.
pub(crate) fn drawn(picture: RoadmapPicture, id: &ElementId, near: f32, cx: &App) -> El {
    let nearer = |scene: El| nearer(scene, near);
    let (name, scene) = match picture {
        RoadmapPicture::Installer => ("installer", nearer(installer())),
        RoadmapPicture::Trigger => ("trigger", nearer(trigger(id, cx))),
        RoadmapPicture::Phone => ("phone", phone(id, near)),
        RoadmapPicture::Simulator => ("simulator", nearer(simulator())),
        RoadmapPicture::Knowledge => ("knowledge", nearer(knowledge())),
        RoadmapPicture::Team => ("team", nearer(team(id, near))),
    };
    part("frame")
        .id(id.clone())
        .attr("data-picture", name)
        .attr("aria-hidden", "true")
        .element(dots(cx))
        .child(scene)
}
