//! The Feature flags menu's dialog (`FeatureFlagsMenu.tsx`).

use std::rc::Rc;

use althar_kit::css::El;
use althar_kit::primitives::{Dialog, FormRow, Problem, Switch};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{IntoElement, ParentElement as _};

use super::FlagsModel;

pub fn flags_dialog(model: &Rc<FlagsModel>) -> Option<Dialog> {
    if !model.open() {
        return None;
    }
    let text = &words().app.settings.feature_flags;
    let accounts = text.flags.accounts;
    let (closes, sets) = (model.clone(), model.clone());
    Some(
        Dialog::new("feature-flags", text.title, move |_, _| closes.close())
            .description(text.description)
            .child(
                El::new()
                    .element(
                        FormRow::new(
                            "accounts",
                            accounts.label,
                            Switch::new("accounts-switch", model.accounts())
                                .label(accounts.label)
                                .on_change(move |on, _, _| sets.set_accounts(on)),
                        )
                        .note(accounts.note)
                        .into_any_element(),
                    )
                    .when(model.failed(), |rows| {
                        rows.element(Problem::new("flags-failed", text.failed).into_any_element())
                    }),
            ),
    )
}
