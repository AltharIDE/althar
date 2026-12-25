//! What draws dictation: on a composer ([`dictating`]), what is carried with the person once they leave its composer
//! (`Carried.tsx`), and the window's own, said from anywhere (`Loose.tsx`), both at the window's foot where no composer
//! shows ([`DictationOver`]).
//!
//! What is carried shows over the composer on screen, above all that floats there, so it covers none of it. It says
//! whose it is, and stops, throws away, and once written, sends it there, or moves it into the composer on screen
//! instead. Sending from here says it as its composer would when nothing else is picked: after what is under way. A task
//! with no lead on it is sent from its own composer, which starts one; so is a draft with images.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::dictation::Dictates;
use althar_kit::css::{Module, el};
use althar_kit::foundations::{chord, keys};
use althar_kit_composer::composer::{Composer, Dictation, DictationInput, FailedRecording};
use althar_kit_composer::dictation_pill::{
    DictationPill, DictationPillAction, DictationPillPhase, DictationPillProps,
};
use althar_kit_composer::dictation_tray::{DictationState, DictationTray};
use althar_words::types::DictationTrayText;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Task, Window, div,
};

use super::sessions::{Destination, Dictations, Phase};
use super::text::length_of;
use super::voice::{Showing, Voice};
use crate::shared::composer::drafts::draft_key;
use crate::shared::words::device;
use crate::state::Saved;
use crate::styles;
use crate::views::live::scope;
use crate::views::{Goes, Going};

static STYLES: Module = styles::module("renderer/shared/dictation/Carried.module.css");

/// The shortcut that starts and stops dictation anywhere in the window, as this system writes it.
pub fn shortcut() -> String {
    chord(&[keys().r#mod, keys().shift, "D"])
}

/// The tray's words for this system: the kit's own are the Mac's; Windows and Linux name their machine and their
/// settings in their own way, and Linux has no settings Althar can open, so it says where to look instead.
fn tray_text() -> DictationTrayText {
    let here = device().this;
    let mut text = words().kit.composer.dictation_tray(here);
    let own = &words().app.conversation.dictation_text;
    if cfg!(target_os = "windows") {
        let own = &own.windows;
        text.offer = own.offer.to_owned();
        text.offer_note = own.offer_note.to_owned();
        text.asking = own.asking.to_owned();
        text.denied_note = own.denied_note.to_owned();
        text.open_privacy = own.open_privacy.to_owned();
        text.no_microphone_note = own.no_microphone_note.to_owned();
    } else if !cfg!(target_os = "macos") {
        let own = &own.linux;
        text.offer = own.offer.to_owned();
        text.offer_note = own.offer_note.to_owned();
        text.asking = own.asking.to_owned();
        text.denied_note = own.denied_note.to_owned();
        text.no_microphone_note = own.no_microphone_note.to_owned();
    }
    text
}

/// What stands between the microphone and dictating, where something does.
fn tray(voice: &Voice, state: DictationState) -> DictationTray {
    let does = |act: fn(&Voice)| {
        let voice = voice.clone();
        move |_: &mut Window, _: &mut App| act(&voice)
    };
    let mut tray = DictationTray::new(SharedString::from(format!("tray-{}", voice.key())), state)
        .text(tray_text())
        .on_download(does(Voice::accept))
        .on_cancel(does(Voice::cancel_download))
        .on_retry(does(Voice::retry))
        .on_discard(does(Voice::discard));
    if voice.settings().is_some() {
        tray = tray.on_open_settings(does(Voice::open_settings));
    }
    if voice.dismissable() {
        tray = tray.on_dismiss(does(Voice::dismiss));
    }
    tray
}

/// `composer` with its dictation on it: the microphone, its tray, the words still arriving, and what is carried from
/// another thread over it. Drawn, its composer shows, so what is said there lands at its caret; no longer drawn, it is
/// carried with the person. The composer as it came where the window can't dictate.
pub fn dictating(
    composer: Composer,
    voice: Option<&Voice>,
    goes: &Goes,
    window: &mut Window,
    cx: &mut App,
) -> Composer {
    let Some(voice) = voice else { return composer };
    let id = SharedString::from(format!("dictating-{}", voice.key()));
    // Shown while its screen is: away from it, a pill carries what is said.
    window.use_passing_state(id, cx, |_, _| voice.show());
    let session = voice.dictations().session(voice.key());
    let written = voice.dictations().drafts().text(voice.key());
    let state = voice.tray();
    let (inputs, input) = voice.inputs();
    let before = (0..=session.at.min(written.len()))
        .rev()
        .find(|at| written.is_char_boundary(*at))
        .unwrap_or_default();
    let dictation = Dictation {
        elapsed: (session.phase == Phase::Listening).then(|| length_of(session.seconds).into()),
        levels: Some(session.levels.to_vec()),
        interim: Some(session.interim.into()),
        at: Some(written[..before].chars().count()),
        kbd: Some(shortcut().into()),
        busy: session.phase == Phase::Writing,
        // Written down while the person was away, and the draft not changed since.
        arrived: session.arrived.is_some_and(|arrived| arrived == written),
        progress: voice.progress(),
        failed: session.failed.map(|_| FailedRecording(session.failure)),
        expanded: Some(state.is_some()),
        inputs: Some(
            (inputs.into_iter())
                .map(|one| DictationInput {
                    id: one.id.into(),
                    label: one.label.into(),
                })
                .collect(),
        ),
        input: input.map(Into::into),
    };
    let (start, stop, choose, open) = (voice.clone(), voice.clone(), voice.clone(), voice.clone());
    let mut composer = composer
        .field(voice.field())
        .dictating(dictation, move |on| {
            on.on_start_dictation = Some(Rc::new(move |_, _| start.press()));
            on.on_stop_dictation = Some(Rc::new(move |_, _| stop.stop()));
            on.on_choose_input = Some(Rc::new(move |id: Option<SharedString>, _, _| {
                choose.choose_input(id.as_deref())
            }));
            on.on_open_inputs = Some(Rc::new(move |opened, _, _| open.inputs_open(opened)));
        });
    if let Some(state) = state {
        composer = composer.tray(tray(voice, state));
    }
    match (voice.dictations().carrying().key).filter(|key| key != voice.key()) {
        Some(key) => match carried(
            voice.dictations(),
            &key,
            Some(voice.key()),
            goes,
            window,
            cx,
        ) {
            Some(pill) => composer.carried(pill),
            None => composer,
        },
        None => composer,
    }
}

/// What a press on the pill does to the thread's dictation it carries.
type Act = Rc<dyn Fn(&Dictations, &str)>;

/// The dictation carried from `key`, over the composer of `here`, or at the window's foot.
fn carried(
    dictations: &Dictations,
    key: &str,
    here: Option<&str>,
    goes: &Goes,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let to = dictations.destination(key)?;
    let there = here.and_then(|here| dictations.destination(here));
    let session = dictations.session(key);
    let draft = dictations.drafts().draft_of(key);
    let id = SharedString::from(format!("carried-{key}"));
    // It didn't go, until it is sent again.
    let unsent = window.use_keyed_state(SharedString::from(format!("unsent-{key}")), cx, |_, _| {
        Rc::new(Cell::new(false))
    });
    let unsent = unsent.read(cx).clone();
    let phase = match session.phase {
        Phase::Listening => DictationPillPhase::Listening,
        Phase::Writing => DictationPillPhase::Writing,
        Phase::Idle if session.failed.is_some() => DictationPillPhase::Failed,
        Phase::Idle => DictationPillPhase::Written,
    };
    let bare = draft.images.is_empty() && draft.files.is_empty();
    let text = &words().app.conversation.carried;
    let action = |label: &str, busy: bool| DictationPillAction {
        label: label.to_owned().into(),
        busy,
    };
    let sending = session.sending.is_some();
    let props = DictationPillProps {
        phase,
        to: to.to.clone().into(),
        elapsed: (session.phase == Phase::Listening).then(|| length_of(session.seconds).into()),
        levels: Some(session.levels.to_vec()),
        words: match phase {
            DictationPillPhase::Written => session.sending.unwrap_or(draft.text),
            _ => session.interim,
        }
        .into(),
        said: (session.failed.as_ref())
            .map(|said| length_of(said.seconds))
            .unwrap_or_default()
            .into(),
        error: unsent.get().then(|| text.didnt_send.into()),
        kbd: Some(shortcut().into()),
        send: (to.thread.is_some() && bare).then(|| action(&to.send, sending)),
        move_: there
            .filter(|_| !sending)
            .map(|there| action(&there.take, false)),
        place: (to.back.is_none() && bare).then(|| action(text.place, false)),
    };
    let with = |act: Act| {
        let (dictations, key) = (dictations.clone(), key.to_owned());
        move |_: &mut Window, _: &mut App| act(&dictations, &key)
    };
    let failed = phase == DictationPillPhase::Failed;
    let changed = (dictations.clone(), key.to_owned());
    let mut pill = DictationPill::new(id, props)
        .on_change(move |words, _, _| {
            let (dictations, key) = &changed;
            dictations.drafts().set_text(key, |_| words.to_string());
        })
        .on_stop(with(Rc::new(|dictations, key| dictations.stop(key))))
        .on_discard(with(Rc::new(move |dictations, key| {
            if failed {
                dictations.discard(key)
            } else {
                dictations.cancel(key)
            }
        })))
        .on_retry(with(Rc::new(|dictations, key| dictations.retry(key))))
        .on_send(with(Rc::new(move |dictations, key| {
            unsent.set(false);
            let unsent = unsent.clone();
            dictations.send(key, move || unsent.set(true));
        })));
    if let Some(here) = here.map(str::to_owned) {
        pill = pill.on_move(with(Rc::new(move |dictations, key| {
            dictations.move_to(key, &here)
        })));
    }
    pill = match to.back {
        Some(back) => {
            let goes = goes.clone();
            pill.on_back(move |_, cx| goes.go(back.clone(), cx))
                // Kept, its composer still says it came while the person was away.
                .on_keep(with(Rc::new(|dictations, key| dictations.keep(key))))
        }
        // No composer to say it to: it is placed, or thrown away.
        None => {
            let goes = goes.clone();
            pill.on_place(move |_, cx| goes.tell(Going::PlaceDictation, cx))
                .on_throw(with(Rc::new(|dictations, key| dictations.throw(key))))
        }
    };
    Some(pill.into_any_element())
}

/// Dictation over the window, drawn once: what is carried, at the window's foot where no composer shows; and what is said
/// from anywhere (ADR-017). The shortcut starts it wherever the person is: where no composer has the caret it is this
/// that listens, in a thread of its own that is carried from the first word. It is written down as any is, and then they
/// choose where it goes: a project's coordinator, a task, an aside, or into the composer on screen, or away.
///
/// The first time, and where the microphone is refused, the tray that a composer would carry says so here, at the foot,
/// over where the pill will be.
pub struct DictationOver {
    voice: Voice,
    goes: Goes,
    _showing: Showing,
    _telling: Task<()>,
}

impl DictationOver {
    pub fn new(
        host: Rc<dyn Dictates>,
        workspace: &Workspace,
        saved: &Saved,
        goes: Goes,
        cx: &mut App,
    ) -> Entity<DictationOver> {
        cx.new(|cx| {
            let (scope, telling) = scope(workspace, cx);
            let dictations = Dictations::of(saved, &scope);
            let voice = Voice::loose(&dictations, host, draft_key::LOOSE, &scope);
            let showing = voice.show();
            // What was said and not placed before the window was closed is carried again, written, to place.
            dictations.carry_again(draft_key::LOOSE);
            let over = DictationOver {
                voice,
                goes,
                _showing: showing,
                _telling: telling,
            };
            over.about(None);
            over
        })
    }

    /// The project whose tab has the window, whose names it spells.
    pub fn about(&self, project: Option<(&Rc<Workspace>, &str)>) {
        let to = Destination {
            to: words().app.conversation.loose.to.to_owned(),
            back: None,
            thread: None,
            send: String::new(),
            take: String::new(),
        };
        self.voice.about(Some(to), project);
    }

    pub fn dictations(&self) -> &Dictations {
        self.voice.dictations()
    }
}

impl Render for DictationOver {
    fn render(&mut self, window: &mut Window, cx: &mut Context<DictationOver>) -> impl IntoElement {
        let carrying = self.dictations().carrying();
        // What couldn't be written down is the pill's to say, with its own Try again.
        let state = (self.voice.tray()).filter(|_| self.voice.dismissable());
        let shown = match (state, carrying) {
            (Some(state), _) => Some(
                el(&STYLES, "dock")
                    .element(tray(&self.voice, state).class(&STYLES, "tray"))
                    .into_any_element(),
            ),
            (None, carrying) if carrying.here.is_none() => carrying.key.and_then(|key| {
                let pill = carried(self.voice.dictations(), &key, None, &self.goes, window, cx)?;
                Some(el(&STYLES, "foot").element(pill).into_any_element())
            }),
            _ => None,
        };
        // The module places it, in the whole of the window, which takes no press of its own.
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .children(shown)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, div, px, size};

    use super::*;

    struct Over;

    impl Render for Over {
        fn render(&mut self, _: &mut Window, _: &mut Context<Over>) -> impl IntoElement {
            let state = DictationState::Offer {
                size: "670 MB".into(),
            };
            let tray = DictationTray::new("tray", state).class(&STYLES, "tray");
            div().size_full().child(el(&STYLES, "dock").element(tray))
        }
    }

    /// At the window's foot the tray is a card of its own, round at each corner: joined to no composer.
    #[gpui_kit::test]
    fn over_the_window_the_tray_is_round_at_its_foot_too(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::views::init(cx);
            // It rises in: there at once.
            cx.set_reduce_motion(true);
        });
        let (_, cx) = cx.add_window_view(|_, _| Over);
        cx.simulate_resize(size(px(900.), px(600.)));
        cx.run_until_parked();
        // Each box is painted in pieces, cut where its corners bend: the tray's, and not the ground, as wide as the window.
        let (round, square) = cx.update(|window, _| {
            let scale = window.scale_factor();
            let tray = |quad: &gpui_kit::Quad| {
                (430. ..460.).contains(&(quad.bounds.size.width.as_f32() / scale))
            };
            let at_the_foot = |quad: &gpui_kit::Quad| {
                let mask = quad.content_mask.bounds;
                let of = |bounds: gpui_kit::Bounds<gpui_kit::ScaledPixels>| {
                    let (origin, size) = (bounds.origin, bounds.size);
                    (origin.x.as_f32(), origin.y.as_f32() + size.height.as_f32())
                };
                let ((left, foot), (from, to)) = (of(quad.bounds), of(mask));
                from <= left && to >= foot
            };
            let quads = window.painted_quads().into_iter();
            (quads.filter(|quad| tray(quad) && at_the_foot(quad)))
                .partition::<Vec<_>, _>(|quad| quad.corner_radii.bottom_left.as_f32() / scale > 8.)
        });
        assert!(
            !round.is_empty() && square.is_empty(),
            "{round:?} {square:?}"
        );
    }
}
