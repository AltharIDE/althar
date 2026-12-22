//! Writing down as someone speaks, and the project's names in it (the renderer's `live.test.ts` and
//! `vocabulary.test.ts`): what is unsettled is written again about once a second, a pause settles a stretch, a stretch
//! without one settles at 25 seconds, and stopping writes down the whole again, unless it is long. Each pass "says" how
//! many seconds it heard, so what it was given shows.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::dictation::{Frame, RATE};
use althar_store::testing::TestRuntime;
use althar_window::model::Scope;
use althar_window::shared::dictation::live::{Live, LiveText, Transcribe, joined};
use althar_window::shared::dictation::vocabulary::{Vocabulary, parts_of, respell, vocabulary_of};
use futures_lite::future::FutureExt as _;

const SECOND: usize = RATE as usize;

type Shown = Rc<RefCell<Vec<LiveText>>>;

struct Said {
    runtime: TestRuntime,
    live: Live,
    shown: Shown,
    /// Where each pass was told to hear from.
    peeked: RefCell<Vec<usize>>,
}

fn said(transcribe: Transcribe) -> Said {
    let runtime = TestRuntime::new();
    let shown = Shown::default();
    let shows = shown.clone();
    let scope = Scope::new(runtime.runtime(), || {});
    let live = Live::new(
        transcribe,
        move |text| shows.borrow_mut().push(text),
        |_| {},
        &scope,
    );
    Said {
        runtime,
        live,
        shown,
        peeked: RefCell::default(),
    }
}

impl Said {
    /// Plays moments from `from` to `to` tenths of a second, loud or quiet.
    fn play(&self, from: usize, to: usize, loud: bool) {
        for tenth in from..=to {
            let end = tenth * SECOND / 10;
            let frame = Frame {
                level: 0.,
                rms: if loud { 0.1 } else { 0.001 },
                end,
            };
            self.live.frame(&frame, |from| {
                self.peeked.borrow_mut().push(from);
                vec![0.; end.saturating_sub(from)]
            });
            self.runtime.run();
        }
    }

    fn finish(&self, seconds: usize, transcribe: &Transcribe) -> String {
        let (live, transcribe) = (self.live.clone(), transcribe.clone());
        let all = vec![0.; seconds * SECOND];
        self.runtime
            .finish(async move { live.finish(&all, &transcribe).await })
            .unwrap()
    }

    fn last(&self) -> (String, String) {
        let shown = self.shown.borrow();
        let last = shown.last().expect("something showed");
        (last.settled.clone(), last.unsettled.clone())
    }
}

/// Writes down how long each pass heard, in seconds; held, it waits to be let go.
#[derive(Clone, Default)]
struct Writer {
    passes: Rc<RefCell<Vec<f64>>>,
    held: Rc<RefCell<Option<async_channel::Receiver<()>>>>,
}

impl Writer {
    fn transcribe(&self) -> Transcribe {
        let me = self.clone();
        Rc::new(move |samples: Vec<f32>| {
            let seconds = (samples.len() as f64 / SECOND as f64 * 10.).round() / 10.;
            me.passes.borrow_mut().push(seconds);
            let held = me.held.borrow().clone();
            async move {
                if let Some(held) = held {
                    let _ = held.recv().await;
                }
                Ok(format!("{seconds}s"))
            }
            .boxed_local()
        })
    }

    /// Holds each pass from now on until what this gives is dropped.
    fn hold(&self) -> async_channel::Sender<()> {
        let (go, held) = async_channel::unbounded();
        *self.held.borrow_mut() = Some(held);
        go
    }

    fn release(&self, go: async_channel::Sender<()>) {
        *self.held.borrow_mut() = None;
        drop(go);
    }
}

/// A writer whose passes say what they are told, in turn, and how many there were.
fn saying(texts: &'static [&'static str]) -> (Transcribe, Rc<Cell<usize>>) {
    let at = Rc::new(Cell::new(0));
    let count = at.clone();
    let transcribe: Transcribe = Rc::new(move |_| {
        let text = texts[count.get().min(texts.len() - 1)];
        count.set(count.get() + 1);
        async move { Ok(text.to_owned()) }.boxed_local()
    });
    (transcribe, at)
}

#[test]
fn keeps_the_words_two_passes_agree_on_and_hides_the_full_stop_until_it_settles() {
    let (writes, _) = saying(&[
        "Open the.",
        "Open the refund.",
        "Open the refunds ledger.",
        "Open a refund ledger now.",
    ]);
    let said = said(writes);
    said.play(1, 42, true);
    // "refunds" was never said twice, so it doesn't stay; "the" was, so a pass that says "a" doesn't move it.
    let shown = said.shown.borrow();
    let unsettled: Vec<&str> = shown.iter().map(|text| text.unsettled.as_str()).collect();
    assert_eq!(
        unsettled,
        [
            "Open the",
            "Open the refund",
            "Open the refunds ledger",
            "Open the refund ledger now",
        ]
    );
}

#[test]
fn settles_a_stretch_the_last_pass_heard_to_its_end_as_it_showed() {
    let (writes, count) = saying(&["Open the refund ledger."]);
    let said = said(writes);
    said.play(1, 20, true);
    said.play(21, 35, false);
    // Quiet, but a pass was due and heard it all; the pause then settles it as it showed, without writing it again.
    assert_eq!(
        said.last(),
        ("Open the refund ledger.".into(), String::new())
    );
    assert_eq!(count.get(), 3);
}

#[test]
fn keeps_what_showed_when_the_pass_as_they_stop_comes_back_much_shorter() {
    let (writes, _) = saying(&[
        "Alpha beta gamma.",
        "Alpha beta gamma.",
        "Alpha beta gamma delta.",
        "Zeta.",
    ]);
    let said = said(writes.clone());
    said.play(1, 20, true);
    said.play(21, 28, false);
    said.play(29, 40, true);
    // The whole pass says one word where five showed: the settled stretch stands, and the rest is written.
    assert_eq!(said.finish(5, &writes), "Alpha beta gamma delta. Zeta.");
}

#[test]
fn hears_a_voice_as_speech_however_long_it_goes_on_without_a_pause() {
    let writer = Writer::default();
    let said = said(writer.transcribe());
    said.play(1, 400, true);
    assert!(writer.passes.borrow().len() > 30);
}

#[test]
fn writes_the_unsettled_again_about_once_a_second_and_settles_a_stretch_at_a_pause() {
    let writer = Writer::default();
    let said = said(writer.transcribe());
    said.play(1, 20, true);
    assert_eq!(said.last(), (String::new(), "2s".into()));
    // Quiet for over half a second: the two seconds settle, with a quarter of a second after the last sound.
    said.play(21, 28, false);
    assert_eq!(said.last(), ("2.3s".into(), String::new()));
    // Quiet goes on: nothing more is written.
    let before = writer.passes.borrow().len();
    said.play(29, 40, false);
    assert_eq!(writer.passes.borrow().len(), before);
    // Speech again: only what came after the settled stretch is written.
    said.play(41, 55, true);
    assert_eq!(said.last().0, "2.3s");
    assert_eq!(said.peeked.borrow().last(), Some(&(SECOND * 9 / 4)));
}

#[test]
fn doesnt_settle_a_stretch_too_short_to_stand_alone() {
    let said = said(Writer::default().transcribe());
    said.play(1, 5, true);
    said.play(6, 20, false);
    assert!(
        said.shown
            .borrow()
            .iter()
            .all(|text| text.settled.is_empty())
    );
}

#[test]
fn settles_a_stretch_that_goes_on_without_a_pause() {
    let said = said(Writer::default().transcribe());
    said.play(1, 252, true);
    assert!(
        said.shown
            .borrow()
            .iter()
            .any(|text| !text.settled.is_empty())
    );
}

#[test]
fn runs_one_pass_at_a_time() {
    let writer = Writer::default();
    let said = said(writer.transcribe());
    let go = writer.hold();
    said.play(1, 40, true);
    assert_eq!(writer.passes.borrow().len(), 1);
    writer.release(go);
    said.runtime.run();
    // Freed, it writes down all that is unsettled at once, then a second later again.
    said.play(41, 52, true);
    assert_eq!(*writer.passes.borrow(), [1., 4.1, 5.1]);
}

#[test]
fn writes_down_the_whole_again_when_they_stop_and_ignores_what_was_still_coming() {
    let writer = Writer::default();
    let said = said(writer.transcribe());
    let go = writer.hold();
    said.play(1, 12, true);
    let (live, last) = (said.live.clone(), writer.transcribe());
    let whole =
        (said.runtime).start(async move { live.finish(&vec![0.; 3 * SECOND], &last).await });
    said.runtime.run();
    assert!(!whole.is_done());
    writer.release(go);
    said.runtime.run();
    assert_eq!(whole.take().unwrap(), "3s");
    assert!(said.shown.borrow().is_empty());
}

#[test]
fn keeps_what_settled_when_they_stop_after_a_long_while_and_writes_the_rest() {
    let writes = Writer::default().transcribe();
    let said = said(writes.clone());
    said.play(1, 20, true);
    said.play(21, 28, false);
    assert_eq!(said.finish(100, &writes), "2.3s 97.8s");
}

#[test]
fn shows_nothing_new_for_a_pass_that_fails_and_nothing_once_closed() {
    let said = said(Rc::new(|_| async { Err("no".to_owned()) }.boxed_local()));
    said.play(1, 12, true);
    assert!(said.shown.borrow().is_empty());
    said.live.close();
    said.play(13, 30, true);
    assert!(said.shown.borrow().is_empty());
}

#[test]
fn joins_stretches_going_on_in_lower_case_where_a_sentence_didnt_end() {
    for (first, second, whole) in [
        ("One.", "Two.", "One. Two."),
        ("", "Two.", "Two."),
        ("One.", "", "One."),
        ("I want to", "Open the file.", "I want to open the file."),
        ("I want to", "I think so.", "I want to I think so."),
        ("Check the", "API first.", "Check the API first."),
        (
            "He said “no.”",
            "Then he left.",
            "He said “no.” Then he left.",
        ),
    ] {
        assert_eq!(joined(first, second), whole);
    }
}

fn project() -> Vocabulary {
    names(&[
        "RefundLedger",
        "RefundLedger.ts",
        "refundLedger",
        "RefundLedgerEntry",
        "useEffect",
        "idempotency_key",
        "MAX_RETRIES",
        "kestrel-api",
        "charges.ts",
        "isOpen",
        "getUser",
        "toString",
        "README",
    ])
}

fn names(words: &[&str]) -> Vocabulary {
    vocabulary_of(
        &words
            .iter()
            .map(|&word| word.to_owned())
            .collect::<Vec<_>>(),
    )
}

#[test]
fn says_a_name_as_its_parts() {
    for (name, parts) in [
        ("RefundLedger", ["refund", "ledger"]),
        ("useEffect", ["use", "effect"]),
        ("MAX_RETRIES", ["max", "retries"]),
        ("kestrel-api", ["kestrel", "api"]),
        ("HTTPServer", ["http", "server"]),
        ("v2Client", ["v2", "client"]),
    ] {
        assert_eq!(parts_of(name), parts);
    }
}

#[test]
fn writes_the_projects_names_as_its_code_does() {
    for (said, written) in [
        // The one used most where two are said alike, and the longest that fits.
        (
            "Open use effect in the refund ledger, then refund ledger entry.",
            "Open useEffect in the RefundLedger, then RefundLedgerEntry.",
        ),
        (
            "Check the Idempotency Key and max retries in Kestrel API.",
            "Check the idempotency_key and MAX_RETRIES in kestrel-api.",
        ),
        // What follows a name stays: an ’s, a full stop.
        (
            "The refund ledger’s tests and the refund ledger's.",
            "The RefundLedger’s tests and the RefundLedger's.",
        ),
        // A file the project has, said or written with its ending.
        (
            "Look in refund ledger dot TS and charges dot ts.",
            "Look in RefundLedger.ts and charges.ts.",
        ),
        (
            "Look in refund ledger.TS, not ledger.ts.",
            "Look in RefundLedger.ts, not ledger.ts.",
        ),
        // Names with small words, words a comma parts, and single words are left alone.
        (
            "The task is open, so get user to string it. Refund, ledger.",
            "The task is open, so get user to string it. Refund, ledger.",
        ),
        ("Read the readme.", "Read the readme."),
    ] {
        assert_eq!(respell(said, &project()), written);
    }
}

#[test]
fn leaves_what_was_said_alone_without_the_projects_names() {
    for none in [Vocabulary::default(), names(&["README"])] {
        assert_eq!(respell("the refund ledger", &none), "the refund ledger");
    }
}
