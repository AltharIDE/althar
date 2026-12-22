//! An artifact as a card, every one the same size: a picture of it (or a drawing of its kind), its title, and one row of
//! facts: its kind and its versions, or what is new to you, in violet; then, quiet at the row's end, its open comments, a
//! commit glyph where it is in git, and when. ⋯ shows over its picture while it is pointed at or focused, and pressing it
//! with the other button opens it too.

use std::time::Duration;

use althar_kit::{
    control::focus_handle,
    css::{El, State as States, el},
    foundations::{Icon, IconName, picture::addressed},
    primitives::{
        Align, IconButton, IconButtonSize, LiveDot, Menu, MenuItem, MenuSeparator, MenuTone,
        VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, MouseButton, ObjectFit, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window,
    div,
};

use super::{
    Asks, STYLES, State, button,
    drawings::{Drawing, Inks},
    marked,
    rows::{ArtifactRow, SaveState, glyph_of, kind_name},
};

/// What was new to you shows a beat longer as you come back, then its versions.
const SETTLES: Duration = Duration::from_millis(450);

pub(super) fn card(
    id: &ElementId,
    row: &ArtifactRow,
    asks: &Asks,
    inks: &Inks,
    kept: &Entity<State>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.screens.artifacts;
    let own = |part: &str| -> ElementId {
        (
            id.clone(),
            SharedString::from(format!("card-{}-{part}", row.id)),
        )
            .into()
    };
    let (typed, settling, menu) = {
        let kept = kept.read(cx);
        (
            kept.typed.clone(),
            kept.settling.contains(&row.id),
            kept.menu.as_ref() == Some(&row.id),
        )
    };
    let marks = row.fresh || settling;
    if settling && !row.fresh {
        // Opened while it was new, and seen since: a beat longer, then it goes back to its versions.
        let (kept, row) = (kept.downgrade(), row.id.clone());
        let waits = window.use_keyed_state(own("settles"), cx, |window, cx| {
            window.spawn(cx, async move |cx| {
                cx.background_executor().timer(SETTLES).await;
                let _ = cx.update(|window, cx| {
                    if let Some(kept) = kept.upgrade() {
                        kept.update(cx, |kept, _| kept.settling.remove(&row));
                        window.refresh();
                    }
                });
            })
        });
        let _ = waits;
    }

    let picture = (row.picture.as_ref()).and_then(|src| Some((src.clone(), addressed(src)?)));
    let mut top = el(
        &STYLES,
        if row.drawing && !row.stalled {
            "cardPicture cardDrawn"
        } else {
            "cardPicture"
        },
    )
    .tag("span")
    .attr("aria-hidden", "true");
    top = match picture {
        Some((src, picture)) => top.child(
            El::new()
                .tag("img")
                .attr("src", src)
                .element(picture.size_full().object_fit(ObjectFit::Cover)),
        ),
        None => top.child(
            el(&STYLES, "cardDrawing")
                .tag("span")
                .child(Drawing::of(row.kind).draw(inks)),
        ),
    };

    let mut facts = el(&STYLES, "cardFacts").tag("span");
    if row.drawing && row.stalled {
        facts = facts.child(El::new().tag("span").text(t.undrawn));
    } else if row.drawing {
        facts = facts.child(
            el(&STYLES, "cardLive")
                .tag("span")
                .element(LiveDot::new(own("live")))
                .text(t.drawing),
        );
    } else {
        facts = facts
            .child(
                el(&STYLES, "cardKind")
                    .tag("span")
                    .element(Icon::new(glyph_of(row.kind)).size(12.))
                    .text(kind_name(row.kind)),
            )
            // Its versions, or which is new to you: the two in one place, one showing.
            .child(
                el(
                    &STYLES,
                    if marks {
                        "cardVersions cardMarked"
                    } else {
                        "cardVersions"
                    },
                )
                .tag("span")
                .child(
                    el(&STYLES, "cardFresh")
                        .tag("span")
                        .id(own("fresh"))
                        .attr("aria-hidden", if marks { "false" } else { "true" })
                        .child(
                            el(&STYLES, "cardFreshDot")
                                .tag("span")
                                .id(own("fresh-dot"))
                                .attr("aria-hidden", "true"),
                        )
                        .text(t.fresh(row.version)),
                )
                .child(
                    el(&STYLES, "cardUsual")
                        .tag("span")
                        .id(own("usual"))
                        .attr("aria-hidden", if marks { "true" } else { "false" })
                        .text(t.versions(row.version)),
                ),
            );
    }
    let mut end = el(&STYLES, "cardEnd").tag("span");
    if row.open_comments > 0. {
        end = end.child(
            el(&STYLES, "cardComments")
                .tag("span")
                .on(div()
                    .id(own("comments"))
                    .role(Role::GenericContainer)
                    .aria_label(t.open_comments(row.open_comments)))
                .observed()
                .element(Icon::new(IconName::Comment).size(12.))
                .text(row.open_comments.to_string()),
        );
    }
    let mut git_says = None;
    if let Some(saved) = &row.saved {
        let place = saved.place();
        let (class, says) = match saved.state {
            SaveState::Failed => ("cardGit cardFailed", t.save_failed.to_owned()),
            SaveState::Saving => ("cardGit cardGitSaving", t.saving_to(&place)),
            SaveState::Saved => ("cardGit", t.in_git(&place)),
        };
        end = end.child(
            el(&STYLES, class)
                .tag("span")
                .attr("title", says.clone())
                .element(Icon::new(IconName::Commit).size(12.))
                .element(VisuallyHidden::new(says.clone())),
        );
        git_says = Some(says);
    }
    end = end.child(el(&STYLES, "cardWhen").tag("span").text(row.when.clone()));
    facts = facts.child(end);

    // A press is named by all it says, as a browser names a button.
    let mut named = vec![row.title.to_string()];
    if row.drawing {
        named.push(if row.stalled { t.undrawn } else { t.drawing }.to_owned());
    } else {
        named.push(kind_name(row.kind).to_owned());
        named.push(match marks {
            true => t.fresh(row.version),
            false => t.versions(row.version),
        });
    }
    if row.open_comments > 0. {
        named.push(t.open_comments(row.open_comments));
    }
    named.extend(git_says);
    named.push(row.when.to_string());

    let (opens, opened) = (asks.on_open.clone(), row.clone());
    let (other, which) = (kept.clone(), row.id.clone());
    let within = focus_handle(&own("within"), window, cx);
    let in_focus = within.contains_focused(window, cx);
    let press = button(
        el(&STYLES, "card"),
        own("open"),
        named.join(" ").into(),
        move |window, cx| opens(&opened, window, cx),
        window,
        cx,
    )
    .child(top)
    .child(
        el(&STYLES, "cardWords")
            .tag("span")
            .child(marked(
                el(&STYLES, "cardTitle").tag("span"),
                &row.title,
                &typed,
            ))
            .child(facts),
    );
    let more = el(
        &STYLES,
        if menu {
            "cardMore cardMoreOpen"
        } else {
            "cardMore"
        },
    )
    .tag("span")
    .id(own("more"))
    .element(more_of(
        own("menu"),
        own("more-button"),
        row,
        asks,
        menu,
        kept,
    ));
    el(&STYLES, "cardPlace")
        .tag("li")
        .on(div()
            .id(own("place"))
            .role(Role::ListItem)
            .track_focus(&within.tab_stop(false))
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                other.update(cx, |kept, _| kept.menu = Some(which.clone()));
                window.refresh();
            }))
        .observed()
        .state(States::FocusWithin, in_focus)
        .child(press)
        .child(more)
}

/// ⋯: what else it can be asked, each where the host takes it.
fn more_of(
    id: ElementId,
    button: ElementId,
    row: &ArtifactRow,
    asks: &Asks,
    open: bool,
    kept: &Entity<State>,
) -> Menu {
    let t = &words().kit.screens.artifacts;
    let item = |label: &'static str, icon: IconName, on: &super::Opens| {
        let (on, row) = (on.clone(), row.clone());
        MenuItem::new(label)
            .icon(icon)
            .on_select(move |_, window, cx| on(&row, window, cx))
    };
    let (told, which) = (kept.clone(), row.id.clone());
    let mut menu = Menu::new(
        id,
        IconButton::new(button, IconName::More, t.more).size(IconButtonSize::Small),
        t.more,
    )
    .align(Align::End)
    .open(open)
    .on_open_change(move |open, window, cx| {
        told.update(cx, |kept, _| kept.menu = open.then(|| which.clone()));
        window.refresh();
    })
    .child(item(t.open, IconName::Expand, &asks.on_open));
    if let Some(on) = asks.on_save_to.as_ref().filter(|_| !row.drawing) {
        menu = menu.child(item(t.save_to, IconName::Branch, on));
    }
    if let Some(on) = asks.on_download.as_ref().filter(|_| !row.drawing) {
        menu = menu.child(item(t.download, IconName::Download, on));
    }
    if let Some(on) = asks.on_seen.as_ref().filter(|_| row.fresh) {
        menu = menu
            .child(MenuSeparator::new())
            .child(item(t.mark_seen, IconName::Check, on));
    }
    if let Some(on) = &asks.on_delete {
        menu = menu
            .child(MenuSeparator::new())
            .child(item(t.delete, IconName::Remove, on).tone(MenuTone::Danger));
    }
    menu
}
