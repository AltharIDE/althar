//! The menu's dialog: a switch a flag.

use std::rc::Rc;

use althar_kit::css::El;
use althar_kit::primitives::{Dialog, FormRow, Problem, Switch};
use althar_words::words;
use gpui_kit::ParentElement as _;

use super::FlagsModel;
use crate::host::Feature;

/// The dialog, while it is open.
pub fn flags(model: &Rc<FlagsModel>) -> Option<Dialog> {
    if !model.is_open() {
        return None;
    }
    let t = &words().app.settings.feature_flags;
    let closes = model.clone();
    let rows = Feature::ALL.into_iter().map(|feature| {
        let (label, note) = match feature {
            Feature::Accounts => (t.flags.accounts.label, t.flags.accounts.note),
        };
        let sets = model.clone();
        FormRow::new(
            ("feature", feature as usize),
            label,
            Switch::new(("feature-switch", feature as usize), model.on(feature))
                .label(label)
                .on_change(move |on, _, _| sets.set(feature, on)),
        )
        .note(note)
    });
    let mut body = El::new();
    for row in rows {
        body = body.element(row);
    }
    if model.failed() {
        body = body.element(Problem::new("features-failed", t.failed));
    }
    Some(
        Dialog::new("features", t.title, move |_, _| closes.close())
            .description(t.description)
            .child(body),
    )
}
