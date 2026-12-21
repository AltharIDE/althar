//! The window's language (`shared/window/language.ts`), as the main process chose it, put in use before anything draws.
//! Each entry puts it in use first: what the app and the kit read at a module's top level is read in the language set by
//! then.

use althar_words::{locale, set_locale};

/// Puts the language the main process chose (English where it chose none, or one the words don't have) in use, and says
/// what the window's `lang` is: the pseudo-locale reads as English.
pub fn put_in_use(chosen: Option<&str>) -> &'static str {
    set_locale(chosen.unwrap_or("en"));
    match locale().tag() {
        "pseudo" => "en",
        tag => tag,
    }
}
