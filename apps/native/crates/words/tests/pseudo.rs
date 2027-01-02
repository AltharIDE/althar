//! The pseudo-locale: a binary of its own, as the locale in use is the process's.
#![cfg(feature = "pseudo")]

use althar_words::{Locale, locale, set_locale, words};

/// As the web's marks them: a word, a sentence, its pieces around an element, and a table a sentence gives back.
#[test]
fn every_word_and_sentence_is_marked() {
    set_locale("pseudo");
    let pseudo = words();
    assert_eq!(locale(), Locale::Pseudo);
    assert!(!Locale::ALL.contains(&Locale::Pseudo));
    assert_eq!(pseudo.tag, "en-GB");
    assert_eq!(pseudo.kit.foundations.devices.mac.this, "⟦thís Mác⟧");
    let finds = pseudo.kit.board.findings.count(2.);
    assert_eq!(finds, "⟦2 fíndíngs⟧");
    let welcome = pseudo
        .kit
        .screens
        .workspace_welcome(pseudo.kit.foundations.devices.mac.this);
    assert!(welcome.next.starts_with('⟦') && welcome.this_is("x").starts_with('⟦'));
    set_locale("en");
    assert_eq!(words().kit.board.findings.count(2.), "2 findings");
}
