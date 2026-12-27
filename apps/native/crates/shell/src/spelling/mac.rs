//! A Mac's spell checker, asked as Chromium asks it: with the whole text, so it knows the language it is in, answering on
//! a queue of its own.

use std::{cell::OnceCell, ops::Range, ptr::NonNull};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{
    NSArray, NSInteger, NSOrthography, NSRange, NSString, NSTextCheckingResult, NSTextCheckingType,
};

use super::{Answers, Ask};

/// What asks it, its answers going to `answers`. It asks on the thread that draws, as AppKit's are, and waits for
/// nothing there.
pub fn asking(answers: Answers) -> impl Fn(Ask) {
    let checker: OnceCell<Retained<NSSpellChecker>> = OnceCell::new();
    move |ask| {
        let checker = checker.get_or_init(NSSpellChecker::sharedSpellChecker);
        let answers = answers.clone();
        let text = NSString::from_str(&ask.text);
        let whole = NSRange::new(0, text.length());
        let done = RcBlock::new(
            move |_: NSInteger,
                  results: NonNull<NSArray<NSTextCheckingResult>>,
                  _: NonNull<NSOrthography>,
                  _: NSInteger| {
                // SAFETY: AppKit's, which holds for the block's call.
                let results = unsafe { results.as_ref() };
                // The language it takes the text to be in is a result too, of all of it, whether it is asked for or not.
                let wrong: Vec<Range<usize>> = (results.iter())
                    .filter(|result| result.resultType() == NSTextCheckingType::Spelling)
                    .map(|result| {
                        let range = result.range();
                        utf8(&ask.text, range.location..range.location + range.length)
                    })
                    .collect();
                answers.answer(&ask, |word| {
                    !(wrong.iter()).any(|wrong| wrong.start < word.end && word.start < wrong.end)
                });
            },
        );
        // SAFETY: no options are given, so none is of the wrong type, and the block takes what AppKit's says it gives.
        unsafe {
            checker.requestCheckingOfString_range_types_options_inSpellDocumentWithTag_completionHandler(
                &text,
                whole,
                NSTextCheckingType::Spelling.0,
                None,
                0,
                Some(&done),
            );
        }
    }
}

/// A range of UTF-16 units in `text`, as bytes.
pub(crate) fn utf8(text: &str, range: Range<usize>) -> Range<usize> {
    let at = |unit: usize| {
        let mut units = 0;
        for (byte, c) in text.char_indices() {
            if units >= unit {
                return byte;
            }
            units += c.len_utf16();
        }
        text.len()
    };
    at(range.start)..at(range.end)
}
