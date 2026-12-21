//! The window's side of the language: what main chose, put in use as the entry loads, before anything draws.
//!
//! The words have English only so far, so the pseudo-locale case reads as the language it falls back to.

use althar_window::shared::window::language::put_in_use;
use althar_words::{Locale, locale, set_locale};

#[test]
fn is_what_the_main_process_chose_and_english_where_nothing_says() {
    // One test: the language in use is the process's.
    let tag = Locale::En.tag();
    assert_eq!(put_in_use(Some(tag)), tag);
    assert_eq!(locale(), Locale::En);
    // Where nothing says, or what isn't one of the words': English.
    assert_eq!(put_in_use(None), tag);
    assert_eq!(put_in_use(Some("xx")), tag);
    assert_eq!(locale(), Locale::En);
    set_locale("en");
}
