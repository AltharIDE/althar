//! Saying the words instead of typing them: the recording's button, with how long it has run, and the menu of
//! microphones.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, el},
    forced::Forced,
    foundations::{Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::{
        Align, IconButton, Menu, MenuRadioGroup, MenuRadioItem, OpenWith, Placement, Pressable,
    },
};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, Window, div,
};
use serde::Deserialize;

use super::{ComposerHandlers, On, STYLES, Then, text};

/// A microphone to hear from.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct DictationInput {
    pub id: SharedString,
    pub label: SharedString,
}

/// A recording that couldn't be written down, by a number each has its own of: what is sent while dictating is held back
/// where a new one fails, and goes where the one kept is from before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FailedRecording(pub u64);

impl<'de> Deserialize<'de> for FailedRecording {
    /// Whatever a story keeps as its recording.
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<FailedRecording, D::Error> {
        serde::de::IgnoredAny::deserialize(from).map(|_| FailedRecording(0))
    }
}

/// Dictation, as the consumer has it: idle, getting ready, or hearing you.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Dictation {
    /// How long it has been hearing you (0:12), or none while idle.
    pub elapsed: Option<SharedString>,
    pub levels: Option<Vec<f32>>,
    /// The words still arriving, drawn faint where they will land.
    pub interim: Option<SharedString>,
    /// Where in what is written they land, in characters; at its end where none.
    pub at: Option<usize>,
    pub kbd: Option<SharedString>,
    pub busy: bool,
    pub arrived: bool,
    pub progress: Option<f32>,
    /// The recording that couldn't be written down, where one is kept: which it is, never what it holds.
    pub failed: Option<FailedRecording>,
    pub expanded: Option<bool>,
    pub inputs: Option<Vec<DictationInput>>,
    pub input: Option<SharedString>,
}

/// Beside the microphone: which microphone it hears.
#[derive(IntoElement)]
struct InputsButton {
    id: ElementId,
    label: SharedString,
    expanded: bool,
    focus: gpui_kit::FocusHandle,
    forced: Forced,
}

impl RenderOnce for InputsButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: Some(self.focus),
            expanded: Some(self.expanded),
            ..Pressable::new(self.id.clone(), self.label, self.forced)
        }
        .build(window, cx);
        el(&STYLES, "inputs")
            .tag("button")
            .attr(
                "aria-expanded",
                if self.expanded { "true" } else { "false" },
            )
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(|button| {
                button
                    .aria(Aria {
                        has_popup: Some(althar_kit::aria::HasPopup::Menu),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::ChevronD).size(10.)),
            )
    }
}

/// The recording button: pressed, dictation stops.
struct RecButton {
    id: ElementId,
    label: SharedString,
    forced: Forced,
    on_click: Option<Then>,
}

impl RecButton {
    fn make(self, window: &mut Window, cx: &mut App) -> El {
        let on = self.on_click;
        let (root, pointer) = Pressable {
            on_click: on.map(|on| {
                Rc::new(
                    move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                        on(window, cx)
                    },
                ) as althar_kit::primitives::ClickHandler
            }),
            ..Pressable::new(self.id.clone(), self.label, self.forced)
        }
        .build(window, cx);
        el(&STYLES, "recButton")
            .tag("button")
            .attr("type", "button")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .observed()
    }
}

/// Hearing you: the recording button, your voice drawn as bars, how long, and the stop.
pub(super) fn recording(
    id: &ElementId,
    d: &Dictation,
    stop: Option<Then>,
    forced: Forced,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let t = text();

    let elapsed = d.elapsed.clone()?;
    let levels = d.levels.clone().unwrap_or_else(|| vec![0.; 12]);
    Some(
        RecButton {
            id: (id.clone(), "recording").into(),
            label: t.stop_dictating(&elapsed).into(),
            forced,
            on_click: stop,
        }
        .make(window, cx)
        .child(
            el(&STYLES, "wave")
                .tag("span")
                .attr("aria-hidden", "true")
                // Each bar grows and brightens with its level: named for the motion capture as the web
                // names an element with no class of its own, its tag under its parent's class.
                // Its opacity is set here: the engine reads no `calc()` of plain numbers, so the module's
                // `opacity: calc(0.35 + var(--l, 0) * 0.65)` would stand at its first term.
                .children(levels.into_iter().enumerate().map(|(at, level)| {
                    let level = level.clamp(0., 1.);
                    El::new()
                        .tag("i")
                        .style("--l", format!("{level}"))
                        .style("opacity", format!("{}", 0.35 + level * 0.65))
                        .on(div().id(("level", at)))
                        .finish(|bar| bar.part("wave i").into_any_element())
                })),
        )
        .text(elapsed)
        .child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Square).size(11.)),
        ),
    )
}

/// The microphone: starts dictating, or says how far the words are from written down.
pub(super) fn mic(
    id: &ElementId,
    d: &Dictation,
    on: &ComposerHandlers,
    focus: &FocusHandle,
) -> AnyElement {
    let t = text();
    let label = if d.busy {
        t.dictate_busy.clone()
    } else if let Some(progress) = d.progress {
        t.dictate_progress((progress.clamp(0., 1.) * 100.).round() as f64)
    } else {
        t.dictate.clone()
    };
    let mut mic = IconButton::new((id.clone(), "mic"), IconName::Mic, label)
        .busy(d.busy)
        .track_focus(focus);
    if let Some(kbd) = &d.kbd {
        mic = mic.kbd(kbd.clone());
    }
    if let (false, Some(progress)) = (d.busy, d.progress) {
        mic = mic.progress(progress);
    }
    if let Some(expanded) = d.expanded {
        mic = mic.expanded(expanded);
    }
    match (
        d.elapsed.is_some(),
        &on.on_stop_dictation,
        &on.on_start_dictation,
    ) {
        (true, Some(stop), _) => {
            let stop = stop.clone();
            mic = mic.on_click(move |_, window, cx| stop(window, cx));
        }
        (false, _, Some(start)) => {
            let start = start.clone();
            mic = mic.on_click(move |_, window, cx| start(window, cx));
        }
        _ => {}
    }
    mic.into_any_element()
}

/// The menu of microphones beside it.
pub(super) fn inputs(
    id: &ElementId,
    d: &Dictation,
    choose: On<Option<SharedString>>,
    on_open: Option<On<bool>>,
    forced: Forced,
) -> AnyElement {
    let t = text();
    let label: SharedString = t.choose_input.clone().into();
    let trigger_id: ElementId = (id.clone(), "inputs").into();
    let trigger = OpenWith(Box::new(move |opening| {
        (
            InputsButton {
                id: trigger_id,
                label,
                expanded: opening.expanded.unwrap_or(false),
                focus: opening.focus,
                forced,
            }
            .into_any_element(),
            true,
        )
    }));
    let listed = d.inputs.clone().unwrap_or_default();
    let chosen = d.input.clone().unwrap_or_default();
    let group = MenuRadioGroup::new(t.inputs.clone(), chosen)
        .on_change(move |id, window, cx| choose((!id.is_empty()).then_some(id), window, cx))
        .child(MenuRadioItem::new("", t.system_default.clone()))
        .children(
            listed
                .iter()
                .map(|input| MenuRadioItem::new(input.id.clone(), input.label.clone())),
        );
    let mut menu = Menu::new((id.clone(), "inputs-menu"), trigger, t.inputs.clone())
        .placement(Placement::Above)
        .align(Align::End)
        .width(260.);
    if listed.is_empty() {
        menu = menu.note(t.inputs_note.clone());
    }
    if let Some(on) = on_open {
        menu = menu.on_open_change(move |open, window, cx| on(open, window, cx));
    }
    menu.child(group).into_any_element()
}
