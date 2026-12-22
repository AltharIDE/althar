//! Who changed a section's settings last, under its heading (`ChangedBy.tsx`): quiet, a line for each agent, with what
//! its change moved under the sentence that says who.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::primitives::LinkButton;
use gpui_kit::{AnyElement, ElementId, IntoElement, SharedString};
use jiff::Timestamp;

use super::changed_by::ChangedBy;

static STYLES: Module = Module::new("renderer/features/settings/setting/ChangedBy.module.css");

/// None where no agent changed the section, by its address.
pub fn changed_by(model: &Rc<ChangedBy>, section: &str) -> Option<AnyElement> {
    let changes = model.shown(section, Timestamp::now());
    if changes.is_empty() {
        return None;
    }
    let one = |change: super::changed_by::Change| {
        let mut one = El::new().tag("li").text(change.says);
        if !change.lines.is_empty() {
            let lines = change.lines.into_iter();
            one = one.child(lines.fold(el(&STYLES, "lines").tag("ul"), |list, line| {
                list.child(El::new().tag("li").text(line))
            }));
        }
        if let Some((says, all)) = change.more {
            let (toggles, key) = (model.clone(), change.key.clone());
            let id = ElementId::Name(SharedString::from(format!("changed-by:{}", change.key)));
            one = one.element(
                LinkButton::new(id, says)
                    .expanded(all)
                    .on_click(move |_, _, _| toggles.toggle(&key)),
            );
        }
        one
    };
    let list = el(&STYLES, "changed").tag("ul");
    Some(
        (changes.into_iter())
            .fold(list, |list, change| list.child(one(change)))
            .into_any_element(),
    )
}
