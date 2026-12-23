//! A task's use of this computer, drawn under its thread ([`super::computer`]) by the kit's card.

use std::sync::Arc;

use althar_client::computer::{ComputerState, Control, Phase};
use althar_kit::foundations::keys::{chord, is_mac, keys};
use althar_kit::foundations::vocabulary::ComputerPhase;
use althar_kit_reads::shell::{ImageRef, ImageView};
use althar_kit_thread::computer_use::{ComputerAnswer, ComputerAsk, ComputerLatest, ComputerUse};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{
    App, Context, Entity, Image, ImageFormat, IntoElement as _, ObjectFit, Styled as _,
    StyledImage as _, Subscription, WeakEntity, img,
};

use super::computer::ComputerCard;
use super::screen::TaskScreen;
use crate::shared::computer::{Computer, computer};

/// The card of the task on show, which hears its session.
pub struct ComputerHere {
    card: ComputerCard,
    computer: Entity<Computer>,
    seen: Option<Seen>,
    _heard: Subscription,
}

/// The last thing seen: what is drawn of it, and its own bytes as an address, which it is saved by, as nothing is kept
/// behind it.
#[derive(Clone)]
struct Seen {
    picture: Arc<Image>,
    address: SharedString,
}

fn seen_in(state: Option<&ComputerState>) -> Option<Seen> {
    let seen = state?.preview.as_ref()?;
    let (format, kind) = match seen.mime_type.as_str() {
        "image/jpeg" => (ImageFormat::Jpeg, "jpeg"),
        _ => (ImageFormat::Png, "png"),
    };
    let bytes = seen.file.to_vec();
    let address = format!("data:image/{kind};base64,{}", STANDARD.encode(&bytes));
    Some(Seen {
        picture: Arc::new(Image::from_bytes(format, bytes)),
        address: address.into(),
    })
}

impl ComputerHere {
    /// The card of `task_id`, where this window has a computer.
    pub fn new(task_id: &str, cx: &mut Context<TaskScreen>) -> Option<ComputerHere> {
        let computer = computer(cx)?;
        let card = ComputerCard::new(task_id, &*computer.read(cx).sessions);
        let heard = cx.subscribe(&computer, |this: &mut TaskScreen, _, state, cx| {
            if this.computer.as_mut().is_some_and(|here| here.heard(state)) {
                cx.notify();
            }
        });
        Some(ComputerHere {
            seen: seen_in(card.state()),
            card,
            computer,
            _heard: heard,
        })
    }

    pub fn task_id(&self) -> &str {
        self.card.task_id()
    }

    fn heard(&mut self, state: &ComputerState) -> bool {
        let mine = self.card.heard(state);
        if mine {
            self.seen = seen_in(self.card.state());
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
        if let (Some(of), Some(seen)) = (self.card.seen(), self.seen.clone()) {
            card = card.latest(ComputerLatest {
                of: of.to_owned().into(),
                image: ImageRef {
                    name: of.to_owned().into(),
                    original: Some(seen.address),
                    view: Some(ImageView::new(move |_, _| {
                        img(seen.picture.clone())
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
    use althar_client::computer;

    use super::*;

    #[test]
    fn the_last_thing_seen_is_saved_by_its_own_bytes() {
        let state = ComputerState {
            task_id: "tsk_1".into(),
            thread_id: "thr_1".into(),
            title: "Check the page".into(),
            phase: computer::Phase::Active,
            windows: Vec::new(),
            desktop: false,
            foreground: false,
            action: String::new(),
            request: None,
            preview: Some(computer::Seen {
                file: b"hello".to_vec().into(),
                mime_type: "image/jpeg".into(),
            }),
        };
        let seen = seen_in(Some(&state)).unwrap();
        assert_eq!(seen.address.as_ref(), "data:image/jpeg;base64,aGVsbG8=");
        assert!(seen_in(None).is_none());
    }
}
