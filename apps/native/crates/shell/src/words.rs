//! What AppKit does with words beside spelling them, for a Mac's Edit menu: quotes and dashes curled and drawn out, and the
//! person's own replacements put in, as they type; and what is selected read aloud. Which kinds are on is kept where
//! Chromium keeps it, so Althar goes on with what was chosen in the Electron app; none is, until it is chosen.

use std::{ops::Range, ptr::NonNull};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{
    NSArray, NSInteger, NSOrthography, NSRange, NSString, NSTextCheckingResult, NSTextCheckingType,
    NSUserDefaults, ns_string,
};

use crate::spelling::mac::utf8;

/// A kind of what is put for what is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Quotes,
    Dashes,
    /// What the person has in System Settings, under Keyboard: "omw" for "On my way!".
    Replacements,
}

const KINDS: [Kind; 3] = [Kind::Quotes, Kind::Dashes, Kind::Replacements];

impl Kind {
    /// Where Chromium keeps whether it is on.
    fn kept(self) -> &'static NSString {
        match self {
            Kind::Quotes => ns_string!("WebAutomaticQuoteSubstitutionEnabled"),
            Kind::Dashes => ns_string!("WebAutomaticDashSubstitutionEnabled"),
            Kind::Replacements => ns_string!("WebAutomaticTextReplacementEnabled"),
        }
    }

    fn checked(self) -> NSTextCheckingType {
        match self {
            Kind::Quotes => NSTextCheckingType::Quote,
            Kind::Dashes => NSTextCheckingType::Dash,
            Kind::Replacements => NSTextCheckingType::Replacement,
        }
    }

    pub fn is_on(self) -> bool {
        NSUserDefaults::standardUserDefaults().boolForKey(self.kept())
    }

    pub fn turn(self) {
        NSUserDefaults::standardUserDefaults().setBool_forKey(!self.is_on(), self.kept());
    }
}

/// Whether any kind is on.
pub fn substitutes() -> bool {
    KINDS.into_iter().any(Kind::is_on)
}

/// What goes for the end of `typed`, a line up to the caret, of the kinds that are on: AppKit answers on a queue of its own.
pub fn substituted(typed: &str) -> async_channel::Receiver<Option<(Range<usize>, String)>> {
    let on: Vec<Kind> = KINDS.into_iter().filter(|kind| kind.is_on()).collect();
    of_kinds(typed, &on)
}

fn of_kinds(typed: &str, on: &[Kind]) -> async_channel::Receiver<Option<(Range<usize>, String)>> {
    let (tell, told) = async_channel::bounded(1);
    let kinds = on.iter().fold(0, |all, kind| all | kind.checked().0);
    let line = typed.to_owned();
    let text = NSString::from_str(typed);
    let whole = NSRange::new(0, text.length());
    let done = RcBlock::new(
        move |_: NSInteger,
              results: NonNull<NSArray<NSTextCheckingResult>>,
              _: NonNull<NSOrthography>,
              _: NSInteger| {
            // SAFETY: AppKit's, which holds for the block's call.
            let results = unsafe { results.as_ref() };
            let puts = (results.iter()).find_map(|result| {
                let range = result.range();
                let range = utf8(&line, range.location..range.location + range.length);
                let puts = result.replacementString()?.to_string();
                // What was typed last, or the word it ended, for one of the person's own: what is before is left as it is, a
                // quote typed straight before this was on among it.
                let after = &line[range.end..];
                let ended = result.resultType() == NSTextCheckingType::Replacement
                    && after.chars().count() == 1
                    && !after.ends_with(char::is_alphanumeric);
                let last = after.is_empty() || ended;
                (last && puts != line[range.clone()]).then_some((range, puts))
            });
            let _ = tell.try_send(puts);
        },
    );
    // SAFETY: no options are given, so none is of the wrong type, and the block takes what AppKit's says it gives.
    unsafe {
        NSSpellChecker::sharedSpellChecker()
            .requestCheckingOfString_range_types_options_inSpellDocumentWithTag_completionHandler(
                &text,
                whole,
                kinds,
                None,
                0,
                Some(&done),
            );
    }
    told
}

/// Shows the system's panel of substitutions, or puts it away.
pub fn show_substitutions() {
    let Some(here) = MainThreadMarker::new() else {
        return;
    };
    let panel = NSSpellChecker::sharedSpellChecker().substitutionsPanel(here);
    if panel.isVisible() {
        panel.orderOut(None);
    } else {
        panel.orderFront(None);
    }
}

pub use voice::{speak, stop_speaking};

#[expect(
    deprecated,
    reason = "the voice Chromium speaks by, which is the person's own from System Settings"
)]
mod voice {
    use std::cell::RefCell;

    use objc2::AnyThread as _;
    use objc2::rc::Retained;
    use objc2_app_kit::NSSpeechSynthesizer;
    use objc2_foundation::NSString;

    thread_local! {
        /// The voice, kept while it speaks: it stops as it goes.
        static VOICE: RefCell<Option<Retained<NSSpeechSynthesizer>>> = const { RefCell::new(None) };
    }

    /// Reads `words` aloud by the system's own voice, in place of what it was reading.
    #[expect(
        deprecated,
        reason = "the voice Chromium speaks by, which takes the person's own from System Settings"
    )]
    pub fn speak(words: &str) {
        VOICE.with_borrow_mut(|voice| {
            if voice.is_none() {
                *voice = NSSpeechSynthesizer::initWithVoice(NSSpeechSynthesizer::alloc(), None);
            }
            if let Some(voice) = voice {
                voice.startSpeakingString(&NSString::from_str(words));
            }
        });
    }

    pub fn stop_speaking() {
        VOICE.with_borrow(|voice| {
            if let Some(voice) = voice {
                voice.stopSpeaking();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(typed: &str, on: &[Kind]) -> Option<(Range<usize>, String)> {
        of_kinds(typed, on).recv_blocking().unwrap()
    }

    #[test]
    fn the_end_of_what_is_typed_is_curled_and_drawn_out_and_what_is_before_is_left() {
        let quotes = &[Kind::Quotes];
        let curled = |range: Range<usize>, put: &str| Some((range, put.to_owned()));
        // In German a quote opens low; the text says which language it is in.
        assert_eq!(put("He said \"", quotes), curled(8..9, "\u{201c}"));
        let closes = "He said \"hello there\"";
        assert_eq!(put(closes, quotes), curled(20..21, "\u{201d}"));
        assert_eq!(put("It isn'", quotes), curled(6..7, "\u{2019}"));
        assert_eq!(put("He said \"hello", quotes), None);
        assert_eq!(put("He said \"hello\" ", quotes), None);
        assert_eq!(put("Wait--", &[Kind::Dashes]), curled(4..6, "\u{2014}"));
        assert_eq!(put("Wait--", quotes), None);
    }
}
