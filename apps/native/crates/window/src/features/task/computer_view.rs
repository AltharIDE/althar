//! A task's use of this computer, drawn under its thread ([`super::computer`]) by the kit's card.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use althar_client::computer::{ComputerState, Control, Phase};
use althar_kit::foundations::keys::{chord, is_mac, keys};
use althar_kit::foundations::vocabulary::ComputerPhase;
use althar_kit_reads::shell::{ImageRef, ImageView};
use althar_kit_thread::computer_use::{ComputerAnswer, ComputerAsk, ComputerLatest, ComputerUse};
use gpui_kit::{
    App, Context, Entity, Image, ImageFormat, IntoElement as _, ObjectFit, SharedString,
    Styled as _, StyledImage as _, Subscription, WeakEntity, img,
};

use super::computer::ComputerCard;
use super::screen::TaskScreen;
use crate::shared::computer::{Computer, computer};

/// The card of the task on show, which hears its session.
pub struct ComputerHere {
    card: ComputerCard,
    computer: Entity<Computer>,
    /// Its last picture, to draw.
    picture: Option<Arc<Image>>,
    /// That picture as its own bytes, which it is saved by.
    address: SharedString,
    _heard: Subscription,
}

fn picture_of(state: Option<&ComputerState>) -> Option<Arc<Image>> {
    let seen = state?.preview.as_ref()?;
    let format = match seen.mime_type.as_str() {
        "image/jpeg" => ImageFormat::Jpeg,
        _ => ImageFormat::Png,
    };
    Some(Arc::new(Image::from_bytes(format, seen.file.to_vec())))
}

/// Lets go of the picture before `now`. GPUI keeps each it decoded until it is told: every frame of a computer watched,
/// else.
fn gone(was: Arc<Image>, now: Option<&Arc<Image>>, cx: &mut App) {
    if now.is_none_or(|now| now.id() != was.id()) {
        was.remove_asset(cx);
    }
}

/// The picture as an address that holds it (`data:`), as `save_picture` takes one.
fn address_of(state: Option<&ComputerState>) -> SharedString {
    let Some(seen) = state.and_then(|state| state.preview.as_ref()) else {
        return SharedString::default();
    };
    let bytes = STANDARD.encode(&seen.file);
    format!("data:{};base64,{bytes}", seen.mime_type).into()
}

impl ComputerHere {
    /// The card of `task_id`, where this window has a computer.
    pub fn new(task_id: &str, cx: &mut Context<TaskScreen>) -> Option<ComputerHere> {
        let computer = computer(cx)?;
        let card = ComputerCard::new(task_id, &*computer.read(cx).sessions);
        let heard = cx.subscribe(&computer, |this: &mut TaskScreen, _, state, cx| {
            if (this.computer.as_mut()).is_some_and(|here| here.heard(state, cx)) {
                cx.notify();
            }
        });
        Some(ComputerHere {
            picture: picture_of(card.state()),
            address: address_of(card.state()),
            card,
            computer,
            _heard: heard,
        })
    }

    pub fn task_id(&self) -> &str {
        self.card.task_id()
    }

    fn heard(&mut self, state: &ComputerState, cx: &mut App) -> bool {
        let mine = self.card.heard(state);
        if mine {
            let was = std::mem::replace(&mut self.picture, picture_of(self.card.state()));
            if let Some(was) = was {
                gone(was, self.picture.as_ref(), cx);
            }
            self.address = address_of(self.card.state());
        }
        mine
    }

    fn does(
        me: &WeakEntity<TaskScreen>,
        act: impl Fn(&mut ComputerCard, &Computer) + 'static,
    ) -> impl Fn(&mut App) + 'static {
        let me = me.clone();
        move |cx| {
            let _ = me.update(cx, |this, cx| {
                if let Some(here) = &mut this.computer {
                    let computer = here.computer.clone();
                    act(&mut here.card, computer.read(cx));
                }
                cx.notify();
            });
        }
    }

    /// The card as it stands; none where the task has no session.
    pub fn drawn(&self, me: &WeakEntity<TaskScreen>) -> Option<ComputerUse> {
        let state = self.card.state()?;
        let phase = match state.phase {
            Phase::Asking => ComputerPhase::Asking,
            Phase::Active => ComputerPhase::Active,
            Phase::Paused => ComputerPhase::Paused,
            Phase::Stopped => ComputerPhase::Stopped,
        };
        let control =
            |control| Self::does(me, move |card, on| card.control(control, &*on.sessions));
        let (take_over, resume, stop) = (
            control(Control::Pause),
            control(Control::Resume),
            control(Control::Stop),
        );
        let answering = me.clone();
        let mut card = ComputerUse::new("computer-use", phase, state.action.clone())
            .on_answer(move |given, _, cx| {
                let does = Self::does(&answering, move |card, on| {
                    card.answer(&given.ask, given.allow, &*on.sessions);
                });
                does(cx);
            })
            .on_take_over(move |_, cx| take_over(cx))
            .on_resume(move |_, cx| resume(cx))
            .on_stop(move |_, cx| stop(cx));
        if let Some(ask) = self.card.ask() {
            card = card.ask(ComputerAsk {
                id: ask.id.clone().into(),
                reason: ask.reason.clone().into(),
                display: ask.primary_display,
            });
        }
        if let Some((ask, allow)) = self.card.answered() {
            card = card.answered(ComputerAnswer {
                ask: ask.clone().into(),
                allow: *allow,
            });
        }
        if let (Some(of), Some(picture)) = (self.card.seen(), self.picture.clone()) {
            card = card.latest(ComputerLatest {
                of: of.to_owned().into(),
                image: ImageRef {
                    name: of.to_owned().into(),
                    // Only the window holds it: saved as its own bytes.
                    original: Some(self.address.clone()),
                    view: Some(ImageView::new(move |_, _| {
                        img(picture.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain)
                            .into_any_element()
                    })),
                    ..ImageRef::default()
                },
            });
        }
        if let Some(pending) = self.card.pending() {
            card = card.pending(pending);
        }
        if let Some(error) = self.card.error() {
            card = card.error(error);
        }
        // The app stops every session on these keys, from anywhere, where the system lets it have them.
        if is_mac() {
            card = card.stop_keys(chord(&[keys().shift, keys().r#mod, "Esc"]));
        }
        Some(card)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, TestDispatcher};

    use super::*;

    fn frame(byte: u8) -> Arc<Image> {
        Arc::new(Image::from_bytes(ImageFormat::Png, vec![byte]))
    }

    /// Of a computer watched, one frame is held: the last, which stays while what is seen is the same.
    #[test]
    fn a_frame_seen_no_more_is_let_go() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let cx = app.add_empty_window();
        let (first, second) = (frame(1), frame(2));
        cx.update(|window, cx| {
            let _ = first.clone().get_render_image(window, cx);
            assert!(first.is_asset_cached(cx));
            gone(first.clone(), Some(&frame(1)), cx);
            assert!(first.is_asset_cached(cx));
            let _ = second.clone().get_render_image(window, cx);
            gone(first.clone(), Some(&second), cx);
            assert!(!first.is_asset_cached(cx) && second.is_asset_cached(cx));
        });
    }
}
