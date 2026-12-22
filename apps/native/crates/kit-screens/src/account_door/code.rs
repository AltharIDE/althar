//! `screens/AccountDoor/SignInCode`: the code Althar shows while the browser confirms it: its letters a cell each, large
//! and in mono, so they read back against the browser's at a glance; under them where it stands, then the quiet ways on.
//! While the cloud is asked for one, its cells hold their place. Run out, they dim, and a new one is a press away. Centred
//! where it is the screen's one thing; set at the start inside a row of settings.

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, el},
    foundations::IconName,
    primitives::{
        Button, ButtonSize, ButtonVariant, CopyButton, CopyText, LinkButton, Problem, Skeleton,
        Spinner, SpinnerSize, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{ElementId, InteractiveElement as _, IntoElement as _, SharedString, div};

use super::{AccountDoorStep, Press, STYLES, pressed};
use crate::whats_new::sub;

/// Six cells, as a code from the cloud has, while it is asked for.
const HOLDING: &str = "XXX-XXX";

/// What the code's ways on do.
pub(super) struct Ways {
    pub open_page: Press,
    pub cancel: Press,
    pub new_code: Press,
}

/// The code of a sign-in under way; none where `step` has none.
pub(super) fn sign_in_code(
    id: &ElementId,
    step: &AccountDoorStep,
    compact: bool,
    ways: Ways,
) -> Option<El> {
    let (code, left, ran_out) = match step {
        AccountDoorStep::Starting => (None, None, false),
        AccountDoorStep::Code { code, left } => (Some(code), Some(left), false),
        AccountDoorStep::RanOut { code } => (Some(code), None, true),
        _ => return None,
    };
    let t = &words().kit.screens.sign_in_code;
    let id = &sub(id, "code");
    let mut cells = el(&STYLES, "cells").when(ran_out, |cells| cells.class(&STYLES, "cellsOut"));
    match code {
        Some(code) => cells = cells.element(VisuallyHidden::new(t.code(code))),
        None => cells = cells.attr("aria-busy", "true"),
    }
    let shown = code.map_or(HOLDING, |code| code.as_ref());
    for (i, letter) in shown.chars().enumerate() {
        let cell = match (letter, code) {
            ('-', _) => el(&STYLES, "dash").tag("span"),
            (_, None) => {
                let holds = Skeleton::new((id.clone(), format!("cell-{i}")));
                el(&STYLES, "cell").tag("span").styling(holds)
            }
            (letter, Some(_)) => el(&STYLES, "cell").tag("span").text(letter.to_string()),
        };
        cells = cells.child(cell.attr("aria-hidden", "true"));
    }
    let status = match ran_out {
        true => el(&STYLES, "status")
            .element(Problem::new(sub(id, "ran-out"), t.ran_out))
            .element(
                Button::new(sub(id, "new"), t.new_code)
                    .size(ButtonSize::Small)
                    .on_click(pressed(ways.new_code)),
            ),
        false => el(&STYLES, "status")
            .tag("p")
            .on(div().id(sub(id, "status")))
            .finish(|status| {
                status
                    .aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .into_any_element()
            })
            .element(Spinner::new(sub(id, "spinner")).size(SpinnerSize::Small))
            .child(El::new().tag("span").text(match code {
                None => t.asking,
                Some(_) => t.waiting,
            }))
            .when_some(left, |status, left| {
                status.child(el(&STYLES, "left").tag("span").text(t.left(left)))
            }),
    };
    let going = code.filter(|_| !ran_out).cloned();
    let open_page = ways.open_page;
    let onward =
        el(&STYLES, "ways")
            .tag("p")
            .when_some(going, |onward, code: SharedString| {
                onward
                    .element(CopyButton::new(sub(id, "copy"), code).text(CopyText {
                        copy: Some(t.copy.into()),
                        copied: None,
                        failed: None,
                    }))
                    // Where the web's button says how the copy went, an item of the row with nothing in it.
                    .child(El::new().tag("span"))
                    .element(
                        Button::new(sub(id, "open"), t.open_page)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .icon(IconName::External)
                            .on_click(pressed(open_page)),
                    )
            })
            .child(El::new().tag("button").styling(
                LinkButton::new(sub(id, "cancel"), t.cancel).on_click(pressed(ways.cancel)),
            ));
    let set = if compact {
        "codeCompact"
    } else {
        "codeCentred"
    };
    Some(
        el(&STYLES, "code")
            .class(&STYLES, set)
            .child(cells)
            .child(status)
            .child(onward),
    )
}
