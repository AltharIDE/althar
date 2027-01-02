//! Words an agent said, selected in a conversation's thread (`QuoteSelected.tsx`): Quote over them, or Q, puts them in
//! its composer at once, quoted ahead of where its caret was ([`super::composer::Composer::quote`]), and the
//! coordinator's offers Ask in an aside beside it.

use althar_kit::text::Selection;
use althar_kit_thread::selecting::Selecting;
use gpui_kit::Entity;

use crate::shared::dictation::Voice;

/// What the words selected in a thread are for. No Quote while dictation writes into the composer: what is said lands
/// where its caret was, and the field is its own until it is done.
pub fn quote_selected(
    selection: &Entity<Selection>,
    voice: Option<&Voice>,
    quote: impl Fn(&str) + 'static,
) -> Selecting {
    let selecting = Selecting::new(selection);
    match voice.is_some_and(Voice::writing) {
        true => selecting,
        false => selecting.on_quote(move |words, window, _| {
            quote(words);
            window.refresh();
        }),
    }
}
