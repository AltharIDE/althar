//! Windows' spell checker, in the languages it has.

use ::windows::{
    Win32::{
        Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        },
    },
    core::HSTRING,
};

use super::is_right;

/// What tells a word spelled right in any of `languages` it checks, or none where it checks none, as before Windows 8.
/// Made and asked on one thread, which it takes into COM.
pub fn checker(languages: &[String]) -> Option<impl Fn(&str) -> bool + use<>> {
    // SAFETY: the calls are COM's own, made on this thread once it is in COM, and what they give is counted.
    let checkers: Vec<ISpellChecker> = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let factory: ISpellCheckerFactory =
            CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        (languages.iter())
            .map(|language| HSTRING::from(language.as_str()))
            .filter(|language| (factory.IsSupported(language)).is_ok_and(|has| has.as_bool()))
            .filter_map(|language| factory.CreateSpellChecker(&language).ok())
            .collect()
    };
    (!checkers.is_empty()).then_some({
        move |word: &str| {
            let one = |checker| is_right(word, |part| right(checker, &HSTRING::from(part)));
            checkers.iter().any(one)
        }
    })
}

/// Whether it finds nothing wrong in `word`; one it can't check is right.
fn right(checker: &ISpellChecker, word: &HSTRING) -> bool {
    // SAFETY: a COM call on the thread the checker was made on.
    let errors = unsafe { checker.Check(word) };
    let Ok(errors) = errors else { return true };
    let mut error = None;
    // SAFETY: as above; it writes the first error, or leaves none.
    let _ = unsafe { errors.Next(&mut error) };
    error.is_none()
}
