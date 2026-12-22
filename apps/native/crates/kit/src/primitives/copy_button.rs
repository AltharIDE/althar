//! `primitives/CopyButton`: copies, then says so for a moment.

use std::{rc::Rc, time::Duration};

use althar_words::{types::CopyButtonText, words};
use gpui_kit::{
    AnyElement, App, ClipboardItem, ElementId, Entity, IntoElement, RenderOnce, SharedString,
    Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    control::focus_handle,
    css::Module,
    foundations::IconName,
    observe::live_beside,
    primitives::{ActionButton, ActionTone, Tooltip},
    slot::{Slottable, Slotted},
};

static STYLES: Module = Module::new("primitives/CopyButton/CopyButton.module.css");

/// How long it says it copied (or couldn't) before it offers to copy again.
pub const SAID_FOR: Duration = Duration::from_millis(1400);

/// What a copy came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Copied {
    #[default]
    Idle,
    Done,
    Failed,
}

/// The words a copy button says, each in place of the kit's where given.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CopyText {
    /// The button's name, and its label when not ghost.
    pub copy: Option<SharedString>,
    pub copied: Option<SharedString>,
    pub failed: Option<SharedString>,
}

impl CopyText {
    fn over(&self, kit: &CopyButtonText) -> (SharedString, SharedString, SharedString) {
        (
            self.copy.clone().unwrap_or(kit.copy.into()),
            self.copied.clone().unwrap_or(kit.copied.into()),
            self.failed.clone().unwrap_or(kit.failed.into()),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CopyTone {
    #[default]
    Default,
    OnDark,
}

/// What a story's JSON gives a copy button, beside what writes to the clipboard.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CopyButtonProps {
    /// What goes on the clipboard.
    pub value: SharedString,
    pub text: CopyText,
    /// Icon only until it has copied; the label is still read out.
    pub ghost: bool,
    pub tone: CopyTone,
    /// Its button disabled, as the web's `disabled` reaches it through `...rest`.
    pub disabled: bool,
}

/// What writes to the clipboard: GPUI's by default; a test or a shell may pass its own, which may refuse.
pub type Write = Rc<dyn Fn(&str, &mut App) -> Result<(), ()>>;

/// It copied: given what went on the clipboard.
pub type OnCopy = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What it said last, and which press said it: each press starts the moment again, even when it already says Copied.
#[derive(Clone, Copy, Default)]
struct Saying {
    copied: Copied,
    press: usize,
}

/// Copies, then says so for a moment: `CopyButton::new("copy", "pnpm test refunds")`. If the clipboard refuses, it says
/// that instead. A ghost shows only its glyph until it has copied, and names itself in a tooltip.
///
/// What it said is announced through a polite live region, as the web's `<span aria-live>` beside it is: the kit's
/// stands in the button, so it takes no place of its own in what holds the button.
#[derive(IntoElement)]
pub struct CopyButton {
    id: ElementId,
    props: CopyButtonProps,
    write: Option<Write>,
    on_copy: Option<OnCopy>,
    /// What a part wrapping it puts on its button (`...rest`), as [`Slottable`].
    slot: Slotted,
}

impl CopyButton {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> CopyButton {
        CopyButton {
            id: id.into(),
            props: CopyButtonProps {
                value: value.into(),
                ..CopyButtonProps::default()
            },
            write: None,
            on_copy: None,
            slot: Slotted::default(),
        }
    }

    /// From everything a story's JSON gives it.
    pub fn from_props(id: impl Into<ElementId>, props: CopyButtonProps) -> CopyButton {
        CopyButton {
            props,
            ..CopyButton::new(id, SharedString::default())
        }
    }

    pub fn text(mut self, text: CopyText) -> CopyButton {
        self.props.text = text;
        self
    }

    pub fn ghost(mut self, ghost: bool) -> CopyButton {
        self.props.ghost = ghost;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> CopyButton {
        self.props.disabled = disabled;
        self
    }

    pub fn tone(mut self, tone: CopyTone) -> CopyButton {
        self.props.tone = tone;
        self
    }

    /// Writes with `write` in place of GPUI's clipboard.
    pub fn write(
        mut self,
        write: impl Fn(&str, &mut App) -> Result<(), ()> + 'static,
    ) -> CopyButton {
        self.write = Some(Rc::new(write));
        self
    }

    pub fn on_copy(
        mut self,
        on_copy: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> CopyButton {
        self.on_copy = Some(Rc::new(on_copy));
        self
    }
}

/// Says `copied` for [`SAID_FOR`], then goes back to offering to copy, unless pressed again meanwhile.
fn say(saying: &Entity<Saying>, copied: Copied, cx: &mut App) {
    let press = saying.update(cx, |saying, cx| {
        saying.copied = copied;
        saying.press += 1;
        cx.notify();
        saying.press
    });
    let saying = saying.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SAID_FOR).await;
        let _ = saying.update(cx, |saying, cx| {
            if saying.press == press {
                saying.copied = Copied::Idle;
                cx.notify();
            }
        });
    })
    .detach();
}

/// Put in a slot, its button takes what the part says, as `...rest` gives the web's `ActionButton` Radix's props.
impl Slottable for CopyButton {
    fn slotted(mut self, slotted: Slotted) -> (AnyElement, bool) {
        self.slot = slotted;
        (self.into_any_element(), true)
    }
}

impl RenderOnce for CopyButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        live_beside(&id);
        let (copy, copied, failed) = self.props.text.over(&words().kit.primitives.copy_button);
        let saying = window.use_keyed_state((id.clone(), "copy"), cx, |_, _| Saying::default());
        let now = saying.read(cx).copied;
        let (said, icon) = match now {
            Copied::Idle => (copy.clone(), IconName::Copy),
            Copied::Done => (copied, IconName::Check),
            Copied::Failed => (failed, IconName::Problem),
        };
        let announced = match now {
            Copied::Idle => SharedString::default(),
            _ => said.clone(),
        };
        let show = !self.props.ghost || now != Copied::Idle;
        let button = match show {
            true => ActionButton::new(id.clone(), said),
            false => ActionButton::icon_only(id.clone(), icon, copy.clone()),
        };
        let value = self.props.value.clone();
        let (write, on_copy) = (self.write, self.on_copy);
        let tip: ElementId = (id, "tip").into();
        let focus = focus_handle(&(tip.clone(), "button").into(), window, cx);
        let button = button
            .track_focus(&focus)
            .says(announced)
            .icon(icon)
            .disabled(self.props.disabled)
            .tone(match self.props.tone {
                CopyTone::Default => ActionTone::Default,
                CopyTone::OnDark => ActionTone::OnDark,
            })
            // `.copy`, and `.done` or `.failed` once it has said so.
            .class(&STYLES, "copy")
            .when(now == Copied::Done, |button| button.class(&STYLES, "done"))
            .when(now == Copied::Failed, |button| {
                button.class(&STYLES, "failed")
            })
            .on_click(move |_, window, cx| {
                let wrote = match &write {
                    Some(write) => write(&value, cx),
                    None => {
                        cx.write_to_clipboard(ClipboardItem::new_string(value.to_string()));
                        Ok(())
                    }
                };
                match wrote {
                    Ok(()) => {
                        say(&saying, Copied::Done, cx);
                        if let Some(on_copy) = &on_copy {
                            on_copy(&value, window, cx);
                        }
                    }
                    Err(()) => say(&saying, Copied::Failed, cx),
                }
            })
            .slotted(self.slot)
            .0;
        // A ghost shows only its glyph, so it names itself in a tooltip.
        match self.props.ghost {
            true => Tooltip::new(tip, button, copy)
                .focus(&focus)
                .into_any_element(),
            false => button,
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::accesskit;

    use super::*;
    use crate::primitives::harness::{app, click, frame, inside, nodes, open};

    /// What the live region says, where there is one: what a screen reader reads out as it changes.
    fn said(cx: &mut gpui_kit::VisualTestContext) -> Vec<Option<String>> {
        nodes(cx)
            .iter()
            .filter(|node| node.node.live() == Some(accesskit::Live::Polite))
            .map(|node| node.node.value().map(str::to_owned))
            .collect()
    }

    #[test]
    fn it_says_that_it_copied_in_a_live_region_that_was_empty() {
        for ghost in [false, true] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                CopyButton::new("copy", "pnpm test refunds")
                    .ghost(ghost)
                    .into_any_element()
            });
            assert_eq!(said(cx), vec![None], "ghost: {ghost}");
            click(inside(4., 4.), cx);
            frame(cx);
            assert_eq!(said(cx), vec![Some("Copied".to_owned())], "ghost: {ghost}");
        }
    }

    #[test]
    fn it_says_that_the_clipboard_refused() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            CopyButton::new("copy", "pnpm test refunds")
                .write(|_, _| Err(()))
                .into_any_element()
        });
        click(inside(4., 4.), cx);
        frame(cx);
        assert_eq!(said(cx), vec![Some("Couldn’t copy".to_owned())]);
    }
}
