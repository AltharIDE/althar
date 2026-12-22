//! `screens/WhatsNew/Releases`: every release, each a row that opens its notes in place: this one first, then the ones
//! before, those new to the person said so, and the rest of the changelog on the site.

use std::cmp::Ordering;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{Caret, Disclosure, DisclosureTrigger, Fold, HeadingLevel, OpenWith, Pressable},
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, ElementId, IntoElement as _, ParentElement as _, SharedString, Window};

use super::{
    capitals, heading, link,
    notes::{ChangeKind, ReleaseNotes, compare_versions, dated, named},
    region, set, sub,
};

static STYLES: Module = Module::new("screens/WhatsNew/Releases.module.css");

/// A release, whole: what's new, improved and fixed.
fn notes(id: &ElementId, release: &ReleaseNotes) -> El {
    let kinds = &words().kit.screens.releases.kinds;
    let mut all = el(&STYLES, "notes");
    for (at, kind) in ChangeKind::ALL.into_iter().enumerate() {
        let lines = (release.changes.iter()).filter(|change| change.kind == kind);
        let lines: Vec<El> = lines
            .map(|change| {
                let line = El::new().tag("li");
                match named(&change.text) {
                    (Some(name), rest) => set(
                        line.child(
                            el(&STYLES, "lineName")
                                .tag("b")
                                .text(SharedString::from(format!("{name}. "))),
                        ),
                        &rest,
                    ),
                    (None, _) => set(line, &change.text),
                }
            })
            .collect();
        if lines.is_empty() {
            continue;
        }
        let title = match kind {
            ChangeKind::New => kinds.new,
            ChangeKind::Improved => kinds.improved,
            ChangeKind::Fixed => kinds.fixed,
        };
        let title_id = ElementId::from((id.clone(), format!("part-{at}")));
        all = all.child(
            El::new()
                .tag("section")
                .child(heading(
                    &STYLES,
                    "partTitle",
                    title_id,
                    HeadingLevel::H4,
                    title,
                ))
                .child(el(&STYLES, "lines").tag("ul").children(lines)),
        );
    }
    all
}

/// A release as a row, opening its notes in place.
fn row(id: ElementId, release: &ReleaseNotes, note: SharedString) -> El {
    let trigger = {
        let (id, version, title) = (
            sub(&id, "row"),
            release.version.clone(),
            release.title.clone(),
        );
        OpenWith(Box::new(move |opening| {
            let row = Row {
                id,
                version,
                title,
                note,
                opening,
            };
            (row.into_any_element(), true)
        }))
    };
    let held = notes(&id, release);
    el(&STYLES, "release").styling(
        Disclosure::new(id)
            .child(DisclosureTrigger::new(trigger))
            .child(
                Fold::new()
                    .bleed(false)
                    .child(el(&STYLES, "releaseNotes").child(held)),
            ),
    )
}

/// The row's button, told how its notes stand.
#[derive(gpui_kit::IntoElement)]
struct Row {
    id: ElementId,
    version: SharedString,
    title: SharedString,
    note: SharedString,
    opening: althar_kit::primitives::Opening,
}

impl gpui_kit::RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl gpui_kit::IntoElement {
        let name = format!("{} {} {}", self.version, self.title, self.note);
        let (root, pointer) = Pressable {
            focus: Some(self.opening.focus),
            expanded: self.opening.expanded,
            description: self.opening.description,
            ..Pressable::new(
                self.id.clone(),
                name.into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&STYLES, "releaseRow")
            .tag("button")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(|row| row.observe().into_any_element())
            .child(el(&STYLES, "releaseVersion").tag("span").text(self.version))
            .child(el(&STYLES, "releaseTitle").tag("span").text(self.title))
            .child(el(&STYLES, "releaseWhen").tag("span").text(self.note))
            .element(Caret::new())
    }
}

/// The releases, newest first; `from` is the version the person updated from, and `more` the changelog on the site with
/// the release after which it has the rest.
pub(super) fn releases(
    id: &ElementId,
    releases: &[ReleaseNotes],
    from: Option<&SharedString>,
    more: Option<(&SharedString, &SharedString)>,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let t = &words().kit.screens.releases;
    let id = &sub(id, "releases");
    releases.first()?;
    let rows = releases.iter().enumerate().map(|(at, release)| {
        let new_to_them = (at > 0)
            .then_some(from)
            .flatten()
            .filter(|from| compare_versions(&release.version, from) == Ordering::Greater);
        let note = match new_to_them {
            Some(from) => t.new_since(from).into(),
            None => dated(&release.date),
        };
        row((id.clone(), release.version.clone()).into(), release, note)
    });
    let rows: Vec<El> = rows.collect();
    let out = more.and_then(|(href, from)| {
        let name = SharedString::from(t.earlier(from));
        let link = link(
            &STYLES,
            "out",
            sub(id, "out"),
            href,
            name.clone(),
            window,
            cx,
        )?;
        Some(
            link.text(name)
                .element(Icon::new(IconName::External).size(11.)),
        )
    });
    Some(
        region(
            &STYLES,
            "releases",
            sub(id, "region"),
            t.title.to_uppercase(),
        )
        .child(capitals(
            &STYLES,
            "releasesTitle",
            sub(id, "title"),
            t.title,
        ))
        .children(rows)
        .when_some(out, El::child),
    )
}
