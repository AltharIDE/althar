//! KeepAwake: whether Althar keeps this computer from sleeping while work runs.

use althar_kit::{
    ActiveTheme,
    control::eased_number_over,
    foundations::{Icon, IconName, device::device},
    primitives::{Problem, ProblemSize},
    theme::colour,
};
use althar_tokens as tokens;
use althar_words::{types::KeepAwakeText, words};
use gpui_kit::{App, ElementId, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px};
use std::rc::Rc;

use super::setting::{Rows, SettingNote, SettingSwitch, rows_in};

/// Its words, for this computer: “Keep this Mac awake while work runs”.
pub fn keep_awake_text() -> KeepAwakeText {
    words().kit.setup.keep_awake(device().this)
}

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Whether Althar keeps this computer from sleeping while work runs, and, in a well under it, whether on battery as
/// well; where the system wouldn't let it, said under the switch while it is on. Off, the well rests, faded.
#[derive(IntoElement)]
pub struct KeepAwake {
    id: ElementId,
    on: bool,
    on_battery: bool,
    refused: bool,
    on_change: Option<OnChange>,
    on_battery_change: Option<OnChange>,
    text: Option<KeepAwakeText>,
}

impl KeepAwake {
    pub fn new(id: impl Into<ElementId>, on: bool, on_battery: bool) -> KeepAwake {
        KeepAwake {
            id: id.into(),
            on,
            on_battery,
            refused: false,
            on_change: None,
            on_battery_change: None,
            text: None,
        }
    }

    /// The system wouldn't hold this computer awake when last asked: said in the note's place while it is on.
    pub fn refused(mut self, refused: bool) -> KeepAwake {
        self.refused = refused;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    pub fn on_battery_change(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_battery_change = Some(Rc::new(handler));
        self
    }

    /// Its words, in place of its own.
    pub fn text(mut self, text: KeepAwakeText) -> KeepAwake {
        self.text = Some(text);
        self
    }
}

impl RenderOnce for KeepAwake {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = self.text.unwrap_or_else(keep_awake_text);
        let note = if self.on && self.refused {
            SettingNote::element(
                Problem::new((self.id.clone(), "refused"), t.refused.clone())
                    .size(ProblemSize::Small),
                t.refused.clone(),
            )
        } else {
            SettingNote::text(t.note.clone())
        };
        // `.well`'s `transition: opacity var(--base) var(--ease)`, to `.wellOff`'s 0.6.
        let opacity = eased_number_over(
            (self.id.clone(), "well"),
            if self.on { 1. } else { 0.6 },
            tokens::BASE,
            tokens::EASE,
            window,
            cx,
        );
        let mut battery = SettingSwitch::new(
            (self.id.clone(), "battery"),
            t.battery.clone(),
            self.on_battery,
        )
        .disabled(!self.on);
        if let Some(on_battery_change) = self.on_battery_change {
            battery = battery.on_change(move |on, window, cx| on_battery_change(on, window, cx));
        }
        let well = div()
            .px(px(12.))
            .rounded(px(10.))
            .bg(colour(cx.theme().tokens.inset))
            .opacity(opacity)
            .child(rows_in(
                Rows::well(),
                div().flex().flex_col().child(battery),
            ));
        let mut awake = SettingSwitch::new(self.id, t.title.clone(), self.on)
            .note(note)
            .glyph(Icon::new(IconName::Cup).size(15.))
            .under(well);
        if let Some(on_change) = self.on_change {
            awake = awake.on_change(move |on, window, cx| on_change(on, window, cx));
        }
        awake
    }
}
