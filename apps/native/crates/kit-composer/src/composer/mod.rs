//! `composer/Composer`: the one composer, for the project conversation and for a task. Two rows: what you are writing,
//! then where it goes. Enter sends, Shift+Enter breaks the line. The lower row holds what the consumer puts there, the
//! model picker and the context meter, quiet until you look. What is attached waits above the field, an image drawn
//! small and anything else as a chip, and goes with what is sent; what was sent while the agent worked waits in a
//! queue above that; what floats on the composer's top edge (`above`, `notice`, `carried`) sits over the end of the
//! thread.
//!
//! The field is gpui-base's `Textarea`, which edits, selects, scrolls and takes an input method's marked text as a
//! browser's textarea does; the frame round it carries the textbox's role, name and value.
//!
//! Not yet here, and said in the port's report: the commands' panel and picks typed after a sign (`commands`,
//! `picks`), the words still arriving while dictating drawn over the field (`dictation.interim`), the recording
//! button with its levels, the composer's own Undo of attachments (`history`), and files dropped or pasted on it
//! (GPUI hands a window external paths, not a browser's `File`s). Their props are read and left alone.

mod commanding;
pub mod history;
pub mod quote;
#[cfg(test)]
#[path = "tests.rs"]
mod web_tests;

use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use crate::commands::{CommandPanel, CommandState, ComposerCommand, PickSource};
use crate::comments::CommentChip;
use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::{focus_as_drawn, focus_handle},
    css::{El, Module, el},
    dom::{floats::telling_floats, refocus},
    forced::{self, Forced, Kind},
    foundations::{
        Icon, IconName,
        keys::{self, keys, mod_key},
    },
    motion::{
        edge_morph::{Edge, edge_held},
        list_motion::{Enter, Options as MotionOptions, list_motion},
        message_motion::message,
    },
    observe::{Observe as _, ObservePart as _},
    primitives::provide::Provide,
    primitives::{
        Align, IconButton, IconButtonSize, IconButtonTone, Kbd, LinkButton, Menu, MenuRadioGroup,
        MenuRadioItem, OpenWith, Placement, Pressable, Problem, ProblemSize, Spinner, SpinnerSize,
        Tooltip,
    },
    theme::colour,
};
use althar_words::{args::KitComposerComposerKeys, types::ComposerText, words};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardEntry, Div, ElementId, Entity, ExternalPaths,
    Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    RenderOnce, Role, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Subscription, Window,
    base::input::{
        Cut, DeleteToBeginningOfLine, DeleteToEndOfLine, DeleteToNextWordEnd,
        DeleteToPreviousWordStart, Escape, IndentInline, InputEditorStyle, InputEvent, MoveDown,
        MoveUp, OutdentInline, Paste, Redo, Textarea, TextareaState, Undo,
    },
    canvas, div, point,
    prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

type NoticeCopy = Rc<dyn Fn() -> AnyElement>;

/// What a notice of its own leaves as what floats changes shape: the whole notice, its line in it, fading where it
/// was (`data-m-ghost="parent"`). A line says it leaves one as it is drawn.
#[derive(Default)]
pub(crate) struct NoticeLeft(RefCell<Option<NoticeCopy>>);

impl NoticeLeft {
    /// The line being drawn leaves `copy` of itself.
    pub(crate) fn leave(&self, copy: impl Fn() -> AnyElement + 'static) {
        *self.0.borrow_mut() = Some(Rc::new(copy));
    }

    fn leaves(self: Rc<Self>, edge: &Edge, notice: AnyElement) -> AnyElement {
        edge.ghost(
            "notice",
            move |_, _, _| match self.0.borrow().as_ref() {
                Some(line) => el(&STYLES, "notice")
                    .on(div().id("notice-left"))
                    .finish(|notice| notice.part("notice").into_any_element())
                    .child(El::new().element(line()))
                    .into_any_element(),
                None => div().into_any_element(),
            },
            notice,
        )
        .into_any_element()
    }
}

/// What of the last line of the words arriving is under its letters: the web scrolls to the letters' own end
/// (`offsetHeight` of the words), not the line's.
const UNDER_LAST: f32 = 3.;

static STYLES: Module = Module::new("composer/Composer/Composer.module.css");

/// How tall the field grows, in lines, before it scrolls: `max-height: 200px` at its line of 13.5 × 1.55.
const MAX_ROWS: usize = 9;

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

/// What was sent while the agent worked.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct QueuedMessage {
    pub id: SharedString,
    /// What it moves by, the same once it is in the thread.
    pub r#move: Option<SharedString>,
    pub text: SharedString,
    pub attached: Option<SharedString>,
}

/// An image to send with what is written.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ComposerImage {
    pub id: SharedString,
    pub name: SharedString,
    pub src: Option<SharedString>,
    pub reading: bool,
}

/// A file or folder to send with what is written.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ComposerFile {
    pub id: SharedString,
    pub name: SharedString,
    pub meta: Option<SharedString>,
    pub folder: bool,
    pub reading: bool,
}

/// What a story's JSON gives a composer, beside its slots and handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComposerProps {
    pub value: SharedString,
    /// Also the field's accessible name.
    pub placeholder: SharedString,
    /// The agent is working: what is sent is queued.
    pub busy: bool,
    /// While the agent works, Enter sends now and the other button queues.
    pub steer: bool,
    pub dictation: Option<Dictation>,
    pub queued: Vec<QueuedMessage>,
    /// The shortcut that focuses the composer, shown when there is nothing to send.
    pub hint: Option<SharedString>,
    /// What it would most likely be told next, in grey where nothing is written.
    pub suggestion: Option<SharedString>,
    pub images: Vec<ComposerImage>,
    pub files: Vec<ComposerFile>,
    /// What the consumer says of what is added: one it refused, and why.
    pub file_note: Option<SharedString>,
    /// What stopping the agent is called, where it isn't the lead: whose turn it ends.
    pub stop: Option<SharedString>,
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
/// A history the consumer keeps beside its draft, and the composer writes its words' steps in.
pub type SharedHistory = Rc<std::cell::RefCell<history::ComposerHistory>>;
type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// How a file came to the composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddedBy {
    Drop,
    Paste,
    Pick,
}

/// A file or folder added to the composer, as read from where it is: the web's `File`, which a browser reads for the
/// page, is here its path, its name and size as the file system says them, and, pasted as a picture with no file
/// behind it, the picture itself.
#[derive(Clone, Debug)]
pub struct AddedFile {
    pub path: Option<std::path::PathBuf>,
    pub name: SharedString,
    pub size: u64,
    pub folder: bool,
    /// A picture pasted with no file behind it.
    pub image: Option<std::sync::Arc<gpui_kit::Image>>,
}

impl AddedFile {
    /// Whether the host would draw it as an image: by its extension, as a drop's type says it on the web.
    pub fn is_picture(&self) -> bool {
        self.image.is_some()
            || self
                .path
                .as_ref()
                .and_then(|path| path.extension())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_string_lossy().to_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "gif" | "webp"
                    )
                })
    }
}

/// What takes the files added: dropped, pasted or picked.
pub type OnAddFiles = Rc<dyn Fn(Vec<AddedFile>, AddedBy, &mut Window, &mut App)>;

/// Reads each path's name, size and kind off the thread that answers the person, then hands them to `on`.
fn read_paths(
    paths: Vec<std::path::PathBuf>,
    by: AddedBy,
    on: OnAddFiles,
    window: &mut Window,
    cx: &mut App,
) {
    if paths.is_empty() {
        return;
    }
    let read = cx.background_executor().spawn(async move {
        paths
            .into_iter()
            .map(|path| {
                let meta = std::fs::metadata(&path).ok();
                AddedFile {
                    name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default()
                        .into(),
                    size: meta.as_ref().map_or(0, |meta| meta.len()),
                    folder: meta.as_ref().is_some_and(|meta| meta.is_dir()),
                    path: Some(path),
                    image: None,
                }
            })
            .collect::<Vec<_>>()
    });
    window
        .spawn(cx, async move |cx| {
            let added = read.await;
            cx.update(|window, cx| on(added, by, window, cx)).ok();
        })
        .detach();
}

/// The composer's handlers, each optional as on the web.
#[derive(Clone, Default)]
pub struct ComposerHandlers {
    pub on_change: Option<On<SharedString>>,
    pub on_submit: Option<On<SharedString>>,
    pub on_send_now: Option<On<SharedString>>,
    pub on_stop_agent: Option<Then>,
    pub on_edit_queued: Option<On<SharedString>>,
    pub on_send_queued_now: Option<On<SharedString>>,
    pub on_unqueue: Option<On<SharedString>>,
    /// Given, the composer takes files and offers its Add files button.
    pub on_add_files: Option<OnAddFiles>,
    pub on_remove_image: Option<On<SharedString>>,
    pub on_remove_file: Option<On<SharedString>>,
    pub on_start_dictation: Option<Then>,
    pub on_stop_dictation: Option<Then>,
    pub on_choose_input: Option<On<Option<SharedString>>>,
    /// The menu of microphones opened, or closed: what there is to choose is read as it opens.
    pub on_open_inputs: Option<On<bool>>,
}

/// Where a composer's caret is and whether its field has the focus, as it was last drawn: for what is said to land there,
/// and for the shortcut that dictates where the person is. Clones are the same.
#[derive(Clone, Default)]
pub struct ComposerField(Rc<std::cell::Cell<Option<(usize, bool)>>>);

impl ComposerField {
    /// Where the caret is, a byte of the words; none before it was drawn.
    pub fn caret(&self) -> Option<usize> {
        self.0.get().map(|(caret, _)| caret)
    }

    pub fn focused(&self) -> bool {
        self.0.get().is_some_and(|(_, focused)| focused)
    }

    /// Says where it is, as the composer does as it is drawn.
    pub fn set(&self, caret: usize, focused: bool) {
        self.0.set(Some((caret, focused)));
    }
}

/// An ask for the focus, taken as the composer is drawn: none where none was asked, else where the caret goes in its words
/// (a byte), none for after them.
pub type TakesFocus = Rc<dyn Fn() -> Option<Option<usize>>>;

/// The one composer ([module docs](self)).
#[derive(IntoElement)]
pub struct Composer {
    id: ElementId,
    props: ComposerProps,
    on: ComposerHandlers,
    picker: Option<AnyElement>,
    meter: Option<AnyElement>,
    above: Vec<AnyElement>,
    notice: Vec<AnyElement>,
    carried: Option<AnyElement>,
    field: Option<ComposerField>,
    tray: Option<AnyElement>,
    comments: Vec<CommentChip>,
    commands: Vec<ComposerCommand>,
    picks: Vec<PickSource>,
    history: Option<SharedHistory>,
    takes_focus: Option<TakesFocus>,
    /// The input menu's trigger, forced as a `States` cell asks, taken as it is made.
    inputs_forced: Forced,
    /// The recording button's, likewise.
    rec_forced: Forced,
}

impl Composer {
    pub fn new(id: impl Into<ElementId>, props: ComposerProps) -> Composer {
        let label = text().choose_input;
        Composer {
            id: id.into(),
            props,
            on: ComposerHandlers::default(),
            picker: None,
            meter: None,
            above: Vec::new(),
            notice: Vec::new(),
            carried: None,
            field: None,
            tray: None,
            comments: Vec::new(),
            commands: Vec::new(),
            picks: Vec::new(),
            history: None,
            takes_focus: None,
            inputs_forced: forced::take(Kind::new("button").attr("aria-label", &label)),
            rec_forced: forced::take(Kind::new("button")),
        }
    }

    pub fn handlers(mut self, on: ComposerHandlers) -> Composer {
        self.on = on;
        self
    }

    /// The start of the lower row: which model, how hard. A `ModelPick`.
    pub fn picker(mut self, picker: impl IntoElement) -> Composer {
        self.picker = Some(picker.into_any_element());
        self
    }

    /// Before the send button: how full the context is. A `ContextRing`.
    pub fn meter(mut self, meter: impl IntoElement) -> Composer {
        self.meter = Some(meter.into_any_element());
        self
    }

    /// What floats on the composer's top edge: each thing given stands beside the last.
    pub fn above(mut self, above: impl IntoElement) -> Composer {
        self.above.push(above.into_any_element());
        self
    }

    /// A line on the same edge, nearest the field, under those given before it.
    pub fn notice(mut self, notice: impl IntoElement) -> Composer {
        self.notice.push(notice.into_any_element());
        self
    }

    /// Dictation carried from another thread, centred over the composer.
    pub fn carried(mut self, carried: impl IntoElement) -> Composer {
        self.carried = Some(carried.into_any_element());
        self
    }

    /// What is joined to the composer's top edge, in the flow: a `DictationTray`.
    pub fn tray(mut self, tray: impl IntoElement) -> Composer {
        self.tray = Some(tray.into_any_element());
        self
    }

    /// What a slash at the start does here: the commands this composer offers. Typed, they open on its top edge; one
    /// picked opens into what it acts on, and Enter does it rather than sending the words.
    pub fn commands(mut self, commands: Vec<ComposerCommand>) -> Composer {
        self.commands = commands;
        self
    }

    /// Dictation as it stands, over the props it was made with, and what its microphone does, added to its handlers.
    pub fn dictating(
        mut self,
        dictation: Dictation,
        handles: impl FnOnce(&mut ComposerHandlers),
    ) -> Composer {
        self.props.dictation = Some(dictation);
        handles(&mut self.on);
        self
    }

    /// Says where its caret is, and whether it has the focus, each time it is drawn.
    pub fn field(mut self, field: &ComposerField) -> Composer {
        self.field = Some(field.clone());
        self
    }

    /// Where words are put in it for the person to go on with, it takes the focus as it is next drawn (the app's
    /// `DraftComposer`): `take` says whether it is asked to, once.
    pub fn takes_focus(mut self, take: impl Fn() -> Option<Option<usize>> + 'static) -> Composer {
        self.takes_focus = Some(Rc::new(take));
        self
    }

    /// One history of the words and the attachments taken off, in the order they happened: Undo (⌘Z, Ctrl+Z) takes
    /// back the last, and Redo (⇧⌘Z, Ctrl+Y) does it again. The composer keeps the words' steps in it; the consumer
    /// pushes an attachment's as it takes one off. Without it, the field undoes its words itself.
    pub fn history(mut self, history: SharedHistory) -> Composer {
        self.history = Some(history);
        self
    }

    /// What a sign at the start of any word picks into the words: after `/`, the agent's skills and commands.
    pub fn picks(mut self, picks: Vec<PickSource>) -> Composer {
        self.picks = picks;
        self
    }

    /// Comments to go after what is written, first among what is attached.
    pub fn comments(mut self, comments: Vec<CommentChip>) -> Composer {
        self.comments = comments;
        self
    }
}

/// The composer's words, with its keys as the system draws them.
pub fn text() -> ComposerText {
    words().kit.composer.composer(&KitComposerComposerKeys {
        stop: &mod_key("."),
        send_now: &mod_key(keys().enter),
    })
}

/// What the field keeps across frames: its input, the value the consumer last gave, and the subscription that hears it.
struct Field {
    state: Entity<TextareaState>,
    given: SharedString,
    placeholder: SharedString,
    on_change: Option<On<SharedString>>,
    /// What Enter does, told whether ⌘ (Ctrl) was down: sends, now or queued.
    on_enter: Option<On<bool>>,
    _subscription: Option<Subscription>,
    /// The consumer's history of the words and attachments, where it keeps one.
    history: Option<SharedHistory>,
    /// The words and caret as last seen, for the history's step from them.
    last: history::ComposerWords,
    /// The change on its way isn't typing (pasted, cut, a word taken off whole): a step of its own.
    whole: bool,
}

impl RenderOnce for Composer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = text();
        let theme = cx.theme().tokens;
        let id = self.id.clone();
        let p = self.props;
        let on = self.on;

        // The field: gpui-base's textarea, held to the consumer's value.
        let placeholder_now = {
            let drafted = !p.value.trim().is_empty();
            let dictating = p.dictation.as_ref().is_some_and(|d| d.elapsed.is_some());
            match (&p.suggestion, drafted, p.busy, dictating) {
                (_, _, _, true) => SharedString::from(t.listening.clone()),
                (Some(suggestion), false, false, false) if !suggestion.is_empty() => {
                    suggestion.clone()
                }
                _ => p.placeholder.clone(),
            }
        };
        let field = window.use_keyed_state((id.clone(), "field"), cx, |window, cx| {
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, MAX_ROWS)
                    .submit_on_enter(true)
                    .placeholder(placeholder_now.clone())
                    .default_value(p.value.clone())
            });
            // A draft taken back up: the caret after what is there, to carry on from it.
            let end = p.value.len();
            state.update(cx, |input, cx| input.set_selected_range(end..end, cx));
            Field {
                state,
                given: p.value.clone(),
                placeholder: placeholder_now.clone(),
                on_change: None,
                on_enter: None,
                _subscription: None,
                history: None,
                last: history::ComposerWords::caret_at_end(p.value.to_string()),
                whole: false,
            }
        });
        let state = field.read(cx).state.clone();
        // The words still arriving while dictating: drawn over the field, faint where they will land, with what is
        // written around them, while the field's own text goes clear under them (`.under`).
        let recording_now = p.dictation.as_ref().is_some_and(|d| d.elapsed.is_some());
        let interim = p
            .dictation
            .as_ref()
            .and_then(|d| d.interim.clone())
            .filter(|interim| !interim.is_empty());
        // Words the consumer puts in from outside the field (dictated, a message given back): a step of their own.
        let from_outside = {
            let kept = field.read(cx);
            (kept.given != p.value && kept.state.read(cx).value() != p.value)
                .then(|| p.value.clone())
        };
        {
            let shown = field.read(cx).placeholder.clone();
            let placeholder = placeholder_now.clone();
            state.update(cx, |input, cx| {
                input.set_editor_style(InputEditorStyle {
                    foreground: if interim.is_some() {
                        gpui_kit::transparent_black()
                    } else {
                        colour(theme.t_1)
                    },
                    // `.recording textarea::placeholder`: Listening… in the second ink; clear under the words arriving.
                    muted_foreground: if interim.is_some() {
                        gpui_kit::transparent_black()
                    } else {
                        colour(if recording_now { theme.t_2 } else { theme.t_3 })
                    },
                    caret: colour(theme.t_1),
                    selection: colour(theme.selection),
                    diagnostics: althar_kit::spelling::marks(),
                    ..InputEditorStyle::default()
                });
                if shown != placeholder {
                    input.set_placeholder(placeholder, window, cx);
                }
            });
        }
        if field.read(cx)._subscription.is_none() {
            let kept = field.downgrade();
            let subscription = window.subscribe(&state, cx, move |state, event, window, cx| {
                if let InputEvent::PressEnter {
                    secondary,
                    shift: false,
                } = event
                {
                    let secondary = *secondary;
                    let on = kept
                        .upgrade()
                        .and_then(|kept| kept.read(cx).on_enter.clone());
                    if let Some(on) = on {
                        on(secondary, window, cx);
                    }
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value();
                    let Some(kept) = kept.upgrade() else { return };
                    // The step, from the words as they were: typing on in one run joins the last.
                    let now = {
                        let input = state.read(cx);
                        let range = input.selected_range();
                        history::ComposerWords {
                            text: value.to_string(),
                            start: range.start,
                            end: range.end,
                        }
                    };
                    kept.update(cx, |kept, _| {
                        let before = std::mem::replace(&mut kept.last, now.clone());
                        let whole = std::mem::take(&mut kept.whole);
                        if let Some(history) = &kept.history {
                            let typing = match now.text.len().cmp(&before.text.len()) {
                                _ if whole => None,
                                std::cmp::Ordering::Greater => {
                                    Some(history::ComposerTyping::Insert)
                                }
                                std::cmp::Ordering::Less => Some(history::ComposerTyping::Delete),
                                std::cmp::Ordering::Equal => None,
                            };
                            history.borrow_mut().wrote(before, now, typing);
                        }
                    });
                    kept.update(cx, |kept, _| kept.given = value.clone());
                    if let Some(on) = kept.read(cx).on_change.clone() {
                        on(value, window, cx);
                    }
                }
            });
            field.update(cx, |kept, _| kept._subscription = Some(subscription));
        }
        field.update(cx, |kept, _| {
            kept.given = p.value.clone();
            kept.placeholder = placeholder_now.clone();
            kept.on_change = on.on_change.clone();
            kept.history = self.history.clone();
        });
        if let Some(value) = from_outside {
            put_words(
                &field,
                history::ComposerWords::caret_at_end(value.to_string()),
                true,
                window,
                cx,
            );
        } else if let Some(history) = &self.history {
            // Where the caret is in the words, for what is put in from outside the field to go there, as the web
            // keeps it as the field is left.
            let input = state.read(cx);
            let range = input.selected_range();
            let now = history::ComposerWords {
                text: input.value().to_string(),
                start: range.start,
                end: range.end,
            };
            if history
                .borrow()
                .known()
                .is_none_or(|known| known.text == now.text)
            {
                history.borrow_mut().wrote(now.clone(), now, None);
            }
        }

        // The caret first, then the focus: the words it goes among are the field's by now.
        if let Some(at) = self.takes_focus.as_ref().and_then(|take| take()) {
            state.update(cx, |input, cx| {
                let words = input.value();
                let mut caret = at.unwrap_or(words.len()).min(words.len());
                while !words.is_char_boundary(caret) {
                    caret -= 1;
                }
                input.set_selected_range(caret..caret, cx);
            });
            let focus = state.read(cx).focus_handle(cx);
            focus_as_drawn(&focus, window, cx);
        }

        let attached = self.comments.len() + p.images.len() + p.files.len();

        // Files held over the composer: its edge dashed, and what dropping does said over the field.
        let over = window.use_keyed_state((id.clone(), "over"), cx, |_, _| false);
        // GPUI says no leave: a drag that ended, dropped elsewhere or let go outside, holds nothing over it.
        if *over.read(cx) && !cx.has_active_drag() {
            over.update(cx, |over, _| *over = false);
        }
        let dragging = *over.read(cx) && on.on_add_files.is_some();
        // What is in the field: the consumer's value, or what was typed since, where it hasn't taken it yet.
        let typed = state.read(cx).value();
        let drafted = !typed.trim().is_empty() || attached > 0;
        let steering = p.steer && p.busy && on.on_send_now.is_some();
        let dictating = p
            .dictation
            .as_ref()
            .is_some_and(|d| d.elapsed.is_some() || d.busy);
        // While words arrive or are written down, the field is the dictation's: typing would land where they are about to.
        if state.read(cx).is_editable() == dictating {
            state.update(cx, |input, cx| input.set_readonly(dictating, cx));
        }
        // The commands and picks the words make: not while words arrive or are written down.
        let commanding_kept = window.use_keyed_state((id.clone(), "commanding"), cx, |_, _| {
            commanding::Kept::default()
        });
        if let Some(field) = &self.field {
            let input = state.read(cx);
            field.set(
                input.selected_range().start,
                input.focus_handle(cx).is_focused(window),
            );
        }
        let caret = {
            let focused = state.read(cx).focus_handle(cx).is_focused(window);
            althar_kit::spelling::follow(&state, true, focused, window, cx);
            let input = state.read(cx);
            (focused && input.selected_range().is_empty()).then(|| input.cursor())
        };
        let put: commanding::Put = {
            // The field keeps what its Enter does, which comes to this: held, it would keep itself.
            let field = field.downgrade();
            Rc::new(move |text, caret, window, cx| {
                let Some(field) = field.upgrade() else { return };
                put_words(
                    &field,
                    history::ComposerWords::at(text, caret),
                    true,
                    window,
                    cx,
                )
            })
        };
        let machine = commanding::Machine::new(
            commanding_kept,
            &typed,
            caret,
            dictating || interim.is_some(),
            &self.commands,
            &self.picks,
            put,
            cx,
        );
        // Under the words drawn over it (a command picked, the picks' chips), the field's own text goes clear.
        if interim.is_none() && (machine.picked_command().is_some() || !machine.picked.is_empty()) {
            state.update(cx, |input, _| {
                input.set_editor_style(InputEditorStyle {
                    foreground: gpui_kit::transparent_black(),
                    // `.recording textarea::placeholder`: Listening… in the second ink.
                    muted_foreground: colour(if recording_now { theme.t_2 } else { theme.t_3 }),
                    caret: colour(theme.t_1),
                    selection: colour(theme.selection),
                    diagnostics: althar_kit::spelling::marks(),
                    ..InputEditorStyle::default()
                });
            });
        }
        let finding = matches!(machine.commanding, CommandState::Finding { .. });
        let picked_command = machine.picked_command().cloned();
        let can_send_now = p.busy
            && drafted
            && on.on_send_now.is_some()
            && picked_command.is_none()
            && !(machine.panel_open && finding);
        let suggested = p
            .suggestion
            .clone()
            .filter(|s| !s.is_empty() && !p.busy && !drafted && !dictating);

        // Sends what is written, now or when the agent is done.
        let deliver: On<bool> = {
            let (state, on_submit, on_send_now) =
                (state.clone(), on.on_submit.clone(), on.on_send_now.clone());
            Rc::new(move |now, window, cx| {
                let out: SharedString = state.read(cx).value().trim().to_string().into();
                if out.is_empty() && attached == 0 {
                    return;
                }
                let send = if now { &on_send_now } else { &on_submit };
                if let Some(send) = send {
                    send(out, window, cx);
                }
            })
        };

        // Sent while dictating, it waits for what was said, stopping the recording first; once written down, it goes
        // with the rest, or, where writing it down failed, isn't sent and says so.
        let failed_now = p.dictation.as_ref().and_then(|d| d.failed);
        let finish = window.use_keyed_state((id.clone(), "finish"), cx, |_, _| Finish::default());
        if failed_now.is_none() && finish.read(cx).not_sent {
            finish.update(cx, |finish, _| finish.not_sent = false);
        }
        if let (Some((now, failed_before)), false) = (finish.read(cx).finishing, dictating) {
            finish.update(cx, |finish, _| finish.finishing = None);
            if failed_now.is_some() && failed_before != failed_now {
                finish.update(cx, |finish, _| finish.not_sent = true);
            } else {
                let deliver = deliver.clone();
                window.on_next_frame(move |window, cx| deliver(now, window, cx));
            }
        }
        let finishing = finish.read(cx).finishing.is_some();
        let not_sent = finish.read(cx).not_sent;
        let deliver: On<bool> = {
            let (finish, deliver, stop) = (
                finish.clone(),
                deliver.clone(),
                on.on_stop_dictation.clone(),
            );
            let recording = p.dictation.as_ref().is_some_and(|d| d.elapsed.is_some());
            let machine = machine.clone();
            Rc::new(move |now, window, cx| {
                if finish.read(cx).finishing.is_some() {
                    return;
                }
                // A command is done, never sent as words.
                if machine.enter(window, cx) {
                    return;
                }
                finish.update(cx, |finish, _| finish.not_sent = false);
                if !dictating {
                    return deliver(now, window, cx);
                }
                finish.update(cx, |finish, _| finish.finishing = Some((now, failed_now)));
                if let (true, Some(stop)) = (recording, &stop) {
                    stop(window, cx);
                }
                window.refresh();
            })
        };

        let note = typed.contains('\n').then(|| t.newline_note.clone());

        // Enter sends: while the agent works, ⌘Enter the other way from Enter (now, or queued).
        {
            let deliver = deliver.clone();
            // A voice note alone is something to send now too.
            let send_now_by_key = p.busy && (drafted || dictating) && on.on_send_now.is_some();
            field.update(cx, |kept, _| {
                kept.on_enter = Some(Rc::new(move |command, window, cx| {
                    deliver(send_now_by_key && command != steering, window, cx)
                }));
            });
        }
        let (stop_agent, take) = (on.on_stop_agent.clone(), suggested.clone());
        let on_change = on.on_change.clone();
        let busy = p.busy;
        let empty = typed.trim().is_empty();
        let entering = field.downgrade();
        let textarea = El::new()
            .tag("textarea")
            .when(interim.is_some() || picked_command.is_some(), |textarea| {
                textarea.class(&STYLES, "under")
            })
            .when(!machine.picked.is_empty(), |textarea| {
                textarea.class(&STYLES, "marked")
            })
            .attr("rows", "1")
            .on(div()
                .id((id.clone(), "field"))
                .role(Role::MultilineTextInput)
                .aria_label(p.placeholder.clone())
                .when(!typed.is_empty(), |host| host.aria_value(typed.clone()))
                // Its caret and what is selected of it, which the text area under it has.
                .when_some(state.read(cx).accessible_text(window), |host, text| {
                    host.a11y_synthetic_children(text)
                })
                .when_some(note.clone(), |host, note| host.aria_description(note))
                .when(!placeholder_now.is_empty(), |host| {
                    host.aria_placeholder(placeholder_now.clone())
                })
                .when_some(on.on_add_files.clone(), |host, add| {
                    host.capture_action(move |_: &Paste, window, cx| {
                        // What is pasted as files or a picture is added; words are the field's to paste.
                        let Some(clipboard) = cx.read_from_clipboard() else {
                            cx.propagate();
                            return;
                        };
                        let mut paths = Vec::new();
                        let mut pictures = Vec::new();
                        for entry in clipboard.entries() {
                            match entry {
                                ClipboardEntry::ExternalPaths(external) => {
                                    paths.extend(external.paths().iter().cloned())
                                }
                                ClipboardEntry::Image(image) => pictures.push(AddedFile {
                                    path: None,
                                    name: "image.png".into(),
                                    size: image.bytes().len() as u64,
                                    folder: false,
                                    image: Some(std::sync::Arc::new(image.clone())),
                                }),
                                _ => {}
                            }
                        }
                        if paths.is_empty() && pictures.is_empty() {
                            cx.propagate();
                            return;
                        }
                        // An action heard on its way down goes on to the field unless it is stopped.
                        cx.stop_propagation();
                        if !pictures.is_empty() {
                            add(pictures, AddedBy::Paste, window, cx);
                        }
                        read_paths(paths, AddedBy::Paste, add.clone(), window, cx);
                    })
                })
                .when_some(self.history.clone(), |host, history| {
                    let (redo_history, undo_field, redo_field) =
                        (history.clone(), field.clone(), field.clone());
                    let (key_history, key_field) = (history.clone(), field.clone());
                    // The history's alone: the field's own Undo never runs beside it. By either of the keys, as the web
                    // reads them: the platform's own comes as the action, the other as itself.
                    host.on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if let Some(back) = history_key(event) {
                            cx.stop_propagation();
                            step_history(&key_history, &key_field, back, dictating, window, cx);
                        }
                    })
                    .capture_action(move |_: &Undo, window, cx| {
                        cx.stop_propagation();
                        step_history(&history, &undo_field, true, dictating, window, cx)
                    })
                    .capture_action(move |_: &Redo, window, cx| {
                        cx.stop_propagation();
                        step_history(&redo_history, &redo_field, false, dictating, window, cx)
                    })
                })
                .capture_action({
                    let machine = machine.clone();
                    move |_: &MoveDown, window, cx| match machine.panel_open
                        && !machine.rows.is_empty()
                    {
                        true => {
                            cx.stop_propagation();
                            machine.step(true, window, cx)
                        }
                        false => cx.propagate(),
                    }
                })
                .capture_action({
                    let machine = machine.clone();
                    move |_: &MoveUp, window, cx| match machine.panel_open
                        && !machine.rows.is_empty()
                    {
                        true => {
                            cx.stop_propagation();
                            machine.step(false, window, cx)
                        }
                        false => cx.propagate(),
                    }
                })
                .capture_action({
                    let machine = machine.clone();
                    move |_: &Escape, window, cx| match machine.panel_open {
                        true => {
                            cx.stop_propagation();
                            machine.dismiss(window, cx)
                        }
                        false => cx.propagate(),
                    }
                })
                .capture_action({
                    let (machine, take, on_change) =
                        (machine.clone(), take.clone(), on_change.clone());
                    // Tab: a row of the panel into the field; or the suggestion, to send with Enter or change first.
                    move |_: &IndentInline, window, cx| {
                        if machine.panel_open
                            && let Some(row) = machine.rows.get(machine.on_row).cloned()
                        {
                            cx.stop_propagation();
                            return machine.complete(&row, window, cx);
                        }
                        if let (Some(suggestion), Some(on)) = (&take, &on_change) {
                            cx.stop_propagation();
                            return on(suggestion.clone(), window, cx);
                        }
                        // With neither, on to the next part, as from a web page's field: GPUI's own indents the line.
                        cx.stop_propagation();
                        window.focus_next(cx);
                    }
                })
                .capture_action(|_: &OutdentInline, window, cx| {
                    cx.stop_propagation();
                    window.focus_prev(cx);
                })
                .map(|host| whole_step::<Paste>(host, &field))
                .map(|host| whole_step::<Cut>(host, &field))
                .map(|host| whole_step::<DeleteToPreviousWordStart>(host, &field))
                .map(|host| whole_step::<DeleteToNextWordEnd>(host, &field))
                .map(|host| whole_step::<DeleteToBeginningOfLine>(host, &field))
                .map(|host| whole_step::<DeleteToEndOfLine>(host, &field))
                .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    let command = key.modifiers.platform || key.modifiers.control;
                    // ⌘Enter where the kit's keys are a Mac's but the system's field binds only Ctrl+Enter (on
                    // Linux, as the gallery draws a Mac): it sends as the field's own ⌘Enter does.
                    if key.key == "enter"
                        && !cfg!(target_os = "macos")
                        && key.modifiers.platform
                        && !key.modifiers.control
                        && !key.modifiers.shift
                        && keys::command_down(&key.modifiers)
                        && let Some(on) = entering
                            .upgrade()
                            .and_then(|kept| kept.read(cx).on_enter.clone())
                    {
                        window.prevent_default();
                        cx.stop_propagation();
                        return on(true, window, cx);
                    }
                    // The words are the dictation's while it hears, and the field takes none: Enter still ends it and sends.
                    if dictating
                        && key.key == "enter"
                        && !key.modifiers.shift
                        && let Some(on) = entering
                            .upgrade()
                            .and_then(|kept| kept.read(cx).on_enter.clone())
                    {
                        window.prevent_default();
                        cx.stop_propagation();
                        return on(command, window, cx);
                    }
                    // While the agent works, the stop key interrupts it, from an empty field.
                    if key.key == "."
                        && command
                        && busy
                        && empty
                        && let Some(stop) = &stop_agent
                    {
                        window.prevent_default();
                        cx.stop_propagation();
                        stop(window, cx);
                    }
                }))
            .finish({
                // The textarea's focus is the field's: gpui-base's input has no node of its own.
                let focus = state.read(cx).focus_handle(cx);
                move |host| {
                    althar_kit::observe::say_focus(focus.clone());
                    althar_kit::observe::say_sized();
                    host.aria(Aria {
                        read_only: dictating,
                        ..Aria::default()
                    })
                    .focused_by(&focus)
                    .observe()
                    .into_any_element()
                }
            })
            .element(Textarea::new(&state));

        // The words arriving are what shows while they do: the newest stay in sight, until the person scrolls up to read
        // earlier ones, and again from when they come back to the end.
        let arriving = window
            .use_keyed_state((id.clone(), "arriving"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let newest = window.use_keyed_state((id.clone(), "newest"), cx, |_, _| 0f32);
        // How far it goes is known once it is laid out: read after it, and followed on the frame after.
        let following = interim.is_some().then(|| {
            let (arriving, newest) = (arriving.clone(), newest.clone());
            canvas(
                move |_, window, cx| {
                    let next = (f32::from(arriving.max_offset().y) - UNDER_LAST).max(0.);
                    let was = *newest.read(cx);
                    // At the newest as it was, give or take 4 px: following still.
                    let follows = (f32::from(-arriving.offset().y) - was).abs() <= 4.;
                    if follows && next != was {
                        arriving.set_offset(point(px(0.), px(-next)));
                        newest.update(cx, |newest, _| *newest = next);
                        window.refresh_before_shown();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size(px(0.))
        });
        if interim.is_none() && *newest.read(cx) != 0. {
            newest.update(cx, |newest, _| *newest = 0.);
        }
        let overlay = interim.map(|interim| {
            let value: Vec<char> = p.value.chars().collect();
            let at = p
                .dictation
                .as_ref()
                .and_then(|d| d.at)
                .unwrap_or(value.len())
                .min(value.len());
            let before: String = value[..at].iter().collect();
            let after: String = value[at..].iter().collect();
            let gap_before = !before.is_empty() && !before.ends_with(char::is_whitespace);
            let gap_after = !after.is_empty() && !after.starts_with(char::is_whitespace);
            el(&STYLES, "interim")
                .attr("aria-hidden", "true")
                .on(div()
                    .id((id.clone(), "interim"))
                    .overflow_y_scroll()
                    .track_scroll(&arriving))
                // The words in a box of their own, as long as they are, in the one that scrolls.
                .child(
                    El::new()
                        .child(el(&STYLES, "written").tag("span").text(before))
                        .when(gap_before, |words| words.text(" "))
                        .child(El::new().tag("span").text(interim))
                        .when(gap_after, |words| words.text(" "))
                        .child(el(&STYLES, "written").tag("span").text(after)),
                )
        });
        // A command picked reads as one, in cobalt, and what it takes is written ahead of the caret in grey.
        let command_words = picked_command.as_ref().map(|picked| {
            let value = typed.as_ref();
            let head = value.len() - picked.words.len();
            let said = picked.exact.as_ref().map_or(0, |exact| {
                picked.words.len() - picked.words.trim_start().len() + exact.name.len()
            });
            let (command, rest) = value.split_at((head + said).min(value.len()));
            let ahead = picked
                .words
                .trim()
                .is_empty()
                .then(|| picked.command.takes.clone())
                .flatten();
            el(&STYLES, "commandWords")
                .attr("aria-hidden", "true")
                .child(
                    el(&STYLES, "commandName")
                        .tag("span")
                        .text(command.to_string()),
                )
                .text(rest.to_string())
                .when_some(ahead, |words, ahead| {
                    words.child(el(&STYLES, "ahead").tag("span").text(ahead))
                })
        });
        // The picks in the words, each a chip, drawn over the field's own letters, which go clear under them.
        let picked_words = (!machine.picked.is_empty()).then(|| {
            crate::picked_words::PickedWords::new(typed.clone(), machine.picked.clone())
                .class(&STYLES, "pickedWords")
                .el()
        });
        // The wheel over the field turns the words arriving, which take no pointer of their own. Where it leaves them
        // says whether the newest are followed from there: at their end, give or take 4 px, and nowhere else.
        // The field stands on it whether words arrive or not: what it holds is known by it, and stays what it was.
        let arrives = overlay.is_some();
        let read_earlier = div()
            .id((id.clone(), "read-earlier"))
            .when(arrives, |field| {
                field.on_scroll(move |event, window, cx| {
                    let turned = f32::from(event.delta.pixel_delta(px(20.)).y);
                    let most = f32::from(arriving.max_offset().y);
                    let far = (turned - f32::from(-arriving.offset().y)).clamp(-most, 0.);
                    arriving.set_offset(point(px(0.), px(far)));
                    let at_end = (-far - (most - UNDER_LAST).max(0.)).abs() <= 4.;
                    newest.update(cx, |newest, _| {
                        *newest = if at_end { -far } else { f32::NAN };
                    });
                    window.refresh();
                    cx.stop_propagation();
                })
            });
        let field_el = el(&STYLES, "field")
            .on(read_earlier)
            .when_some(overlay, |field, overlay| field.child(overlay))
            .when_some(following, El::element)
            .when_some(command_words, |field, words| field.child(words))
            .when_some(picked_words, |field, words| field.child(words))
            .child(textarea)
            // As tall as its words from the frame they are typed in, as the web's script holds it.
            .finish(|field| field.sized_part("field").into_any_element());

        // The send button, the stop, or the key that takes a suggestion or focuses the composer.
        let action: Option<AnyElement> = if finishing {
            Some(
                IconButton::new((id.clone(), "send"), IconName::Up, t.finishing.clone())
                    .tone(IconButtonTone::Fill)
                    .submit()
                    .busy(true)
                    .into_any_element(),
            )
        } else if let (true, Some(picked)) = (drafted, &picked_command) {
            let deliver = deliver.clone();
            Some(
                IconButton::new(
                    (id.clone(), "send"),
                    IconName::Up,
                    picked.action.clone().unwrap_or(t.send.clone().into()),
                )
                .tone(IconButtonTone::Fill)
                .submit()
                .kbd(t.send_key.clone())
                .on_click(move |_, window, cx| deliver(false, window, cx))
                .into_any_element(),
            )
        } else if drafted {
            let label = if p.busy {
                if steering {
                    t.send_now.clone()
                } else {
                    t.queue.clone()
                }
            } else {
                t.send.clone()
            };
            let deliver = deliver.clone();
            Some(
                IconButton::new((id.clone(), "send"), IconName::Up, label)
                    .tone(IconButtonTone::Fill)
                    .submit()
                    .kbd(t.send_key.clone())
                    .on_click(move |_, window, cx| deliver(steering, window, cx))
                    .into_any_element(),
            )
        } else if let (true, Some(stop)) = (p.busy, on.on_stop_agent.clone()) {
            Some(
                IconButton::new(
                    (id.clone(), "stop"),
                    IconName::Square,
                    p.stop.clone().unwrap_or_else(|| t.stop.clone().into()),
                )
                .tone(IconButtonTone::Fill)
                .kbd(t.stop_key.clone())
                .on_click(move |_, window, cx| stop(window, cx))
                .into_any_element(),
            )
        } else if suggested.is_some() {
            Some(
                el(&STYLES, "kbd")
                    .element(Kbd::new(t.take_key.clone()))
                    .into_any_element(),
            )
        } else {
            p.hint.clone().map(|hint| {
                el(&STYLES, "kbd")
                    .element(Kbd::new(hint))
                    .into_any_element()
            })
        };

        // Hearing you: the recording button, your voice drawn as bars, how long, and the stop.
        let recording: Option<El> = p.dictation.as_ref().and_then(|d| {
            let elapsed = d.elapsed.clone()?;
            let stop = on.on_stop_dictation.clone();
            let levels = d.levels.clone().unwrap_or_else(|| vec![0.; 12]);
            Some(
                RecButton {
                    id: (id.clone(), "recording").into(),
                    label: t.stop_dictating(&elapsed).into(),
                    forced: self.rec_forced,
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
        });
        // The microphone's focus, which its tray takes as it opens to ask something.
        let mic_focus = focus_handle(&(id.clone(), "mic").into(), window, cx);
        // It takes it back as the tray closes with the focus in it.
        refocus(
            (id.clone(), "refocus-mic"),
            self.tray.is_some(),
            &mic_focus,
            window,
            cx,
        );
        let mic: Option<AnyElement> =
            p.dictation
                .as_ref()
                .filter(|d| d.elapsed.is_none())
                .map(|d| {
                    let label = if d.busy {
                        t.dictate_busy.clone()
                    } else if let Some(progress) = d.progress {
                        t.dictate_progress((progress.clamp(0., 1.) * 100.).round() as f64)
                    } else {
                        t.dictate.clone()
                    };
                    let mut mic = IconButton::new((id.clone(), "mic"), IconName::Mic, label)
                        .busy(d.busy)
                        .track_focus(&mic_focus);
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
                });

        let inputs = p
            .dictation
            .as_ref()
            .zip(on.on_choose_input.clone())
            .map(|(d, choose)| {
                let forced = self.inputs_forced;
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
                let group =
                    MenuRadioGroup::new(t.inputs.clone(), chosen)
                        .on_change(move |id, window, cx| {
                            choose((!id.is_empty()).then_some(id), window, cx)
                        })
                        .child(MenuRadioItem::new("", t.system_default.clone()))
                        .children(listed.iter().map(|input| {
                            MenuRadioItem::new(input.id.clone(), input.label.clone())
                        }));
                let mut menu = Menu::new((id.clone(), "inputs-menu"), trigger, t.inputs.clone())
                    .placement(Placement::Above)
                    .align(Align::End)
                    .width(260.);
                if listed.is_empty() {
                    menu = menu.note(t.inputs_note.clone());
                }
                if let Some(on) = on.on_open_inputs.clone() {
                    menu = menu.on_open_change(move |open, window, cx| on(open, window, cx));
                }
                menu.child(group).into_any_element()
            });

        let send_now = can_send_now.then(|| {
            let deliver = deliver.clone();
            let label = if steering {
                t.queue.clone()
            } else {
                t.send_now.clone()
            };
            // What it means, as the pointer rests on it.
            let note = if steering {
                t.queue_note.clone()
            } else {
                t.send_now_note.clone()
            };
            let button =
                althar_kit::primitives::ActionButton::new((id.clone(), "send-now"), label.clone())
                    // Its words go where the foot is narrow, as the module's container query says.
                    .words(el(&STYLES, "sendNowLabel").tag("span").text(label.clone()))
                    .kbd(t.send_now_key.clone())
                    .aria_label(label)
                    .on_click(move |_, window, cx| deliver(!steering, window, cx));
            el(&STYLES, "sendNow").element(Tooltip::new((id.clone(), "send-now-tip"), button, note))
        });

        let bar = el(&STYLES, "bar")
            .child(el(&STYLES, "left").when_some(self.picker, |left, picker| left.element(picker)))
            .child(
                el(&STYLES, "right")
                    .when_some(note, |right, note| {
                        right.child(el(&STYLES, "note").tag("span").text(note))
                    })
                    .when_some(send_now, |right, send_now| right.child(send_now))
                    .when_some(self.meter, |right, meter| right.element(meter))
                    .when_some(on.on_add_files.clone(), |right, add| {
                        // What is picked is read from its paths.
                        let took: althar_kit::files::picker::Took =
                            Rc::new(move |paths, window, cx| {
                                read_paths(paths, AddedBy::Pick, add.clone(), window, cx)
                            });
                        let input = althar_kit::files::picker::file_input(took.clone(), window);
                        right
                            .element(
                                IconButton::new(
                                    (id.clone(), "add-files"),
                                    IconName::Clip,
                                    t.add_files.clone(),
                                )
                                .on_click(move |_, window, cx| {
                                    // The system's picker, as the web's file input opens it.
                                    let picked = althar_kit::files::picker::pick_files(cx);
                                    let took = took.clone();
                                    window
                                        .spawn(cx, async move |cx| {
                                            let paths = picked.await;
                                            cx.update(|window, cx| took(paths, window, cx)).ok();
                                        })
                                        .detach();
                                }),
                            )
                            .child(input)
                    })
                    .when_some(recording, |right, recording| right.child(recording))
                    .when_some(mic, |right, mic| right.element(mic))
                    .when_some(inputs, |right, inputs| right.element(inputs))
                    .when_some(action, |right, action| right.element(action)),
            );

        // What was sent while the agent worked.
        let queue = (!p.queued.is_empty()).then(|| {
            let count = p.queued.len() as f64;
            el(&STYLES, "queue")
                .tag("section")
                .on(div()
                    .id((id.clone(), "queue"))
                    .role(Role::Region)
                    .aria_label(SharedString::from(t.queued(count))))
                .observed()
                .child(
                    el(&STYLES, "queueHead")
                        .tag("span")
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Clock).size(11.)),
                        )
                        .text(t.queued(count)),
                )
                .child(
                    el(&STYLES, "queueList")
                        .tag("ol")
                        .on(div().id((id.clone(), "queue-list")).role(Role::List))
                        .observed()
                        .children(p.queued.iter().map(|q| {
                            let item: ElementId = (id.clone(), format!("queued-{}", q.id)).into();
                            let li = el(&STYLES, "queued")
                                .tag("li")
                                .attr("data-item", q.id.clone())
                                .on(div().id(item.clone()).role(Role::ListItem));
                            let li = match q.r#move.clone() {
                                Some(key) => {
                                    let still = q.text.clone();
                                    (li.attr("data-move", key.clone())).finish(move |li| {
                                        message(&key, li, |item| {
                                            item.copy(move |_, _| {
                                                el(&STYLES, "queued")
                                                    .child(
                                                        el(&STYLES, "queuedText")
                                                            .tag("span")
                                                            .text(still.clone()),
                                                    )
                                                    .into_any_element()
                                            })
                                        })
                                    })
                                }
                                None => li.observed(),
                            };
                            li.child(
                                el(&STYLES, "queuedText")
                                    .tag("span")
                                    .text(q.text.clone())
                                    .when_some(q.attached.clone(), |words, attached| {
                                        words.child(el(&STYLES, "queuedAttached").tag("span").text(
                                            format!(
                                                "{}{attached}",
                                                if q.text.is_empty() { "" } else { " · " }
                                            ),
                                        ))
                                    }),
                            )
                            .when_some(on.on_edit_queued.clone(), |li, edit| {
                                let qid = q.id.clone();
                                li.child(
                                    el(&STYLES, "queuedEdit").element(
                                        LinkButton::new(
                                            (item.clone(), "edit"),
                                            t.edit_queued.clone(),
                                        )
                                        .on_click(
                                            move |_, window, cx| edit(qid.clone(), window, cx),
                                        ),
                                    ),
                                )
                            })
                            .when_some(on.on_send_queued_now.clone(), |li, now| {
                                let qid = q.id.clone();
                                li.child(
                                    el(&STYLES, "queuedEdit").element(
                                        LinkButton::new(
                                            (item.clone(), "now"),
                                            t.send_queued_now.clone(),
                                        )
                                        .on_click(
                                            move |_, window, cx| now(qid.clone(), window, cx),
                                        ),
                                    ),
                                )
                            })
                            .when_some(
                                on.on_unqueue.clone(),
                                |li, unqueue| {
                                    let qid = q.id.clone();
                                    li.element(
                                        IconButton::new(
                                            (item.clone(), "unqueue"),
                                            IconName::Close,
                                            t.unqueue(&q.text),
                                        )
                                        .size(IconButtonSize::Small)
                                        .on_click(
                                            move |_, window, cx| unqueue(qid.clone(), window, cx),
                                        ),
                                    )
                                },
                            )
                        })),
                )
        });

        // What is attached: comments, images, then files.
        // An attachment taken off: the composer takes the focus its button had, so Undo is a key away, without going
        // to the field (which can start a chat). Only where the consumer keeps a history.
        let form_focus = self
            .history
            .as_ref()
            .map(|_| focus_handle(&(id.clone(), "form").into(), window, cx));
        // What is attached grows in, and fades once taken off, the rest sliding to where that leaves them.
        // What comes over them moves them too, and nothing else: not a word typed.
        let over_them = {
            let note =
                on.on_add_files.is_some() && p.file_note.as_ref().is_some_and(|it| !it.is_empty());
            let arrived = p
                .dictation
                .as_ref()
                .is_some_and(|dictation| dictation.arrived);
            let mut hasher = DefaultHasher::new();
            for queued in &p.queued {
                queued.id.hash(&mut hasher);
            }
            (note, arrived, not_sent).hash(&mut hasher);
            hasher.finish()
        };
        let lists = list_motion(
            (id.clone(), "attached-motion"),
            vec![(
                SharedString::from("attached"),
                (self.comments.iter())
                    .map(CommentChip::key)
                    .chain(p.images.iter().map(|image| image.id.clone()))
                    .chain(p.files.iter().map(|file| file.id.clone()))
                    .collect(),
            )],
            MotionOptions {
                enter: Enter::Grow,
                revision: over_them,
                ..MotionOptions::default()
            },
            window,
            cx,
        );
        let attachments = (attached > 0).then(|| {
            let list = el(&STYLES, "images")
                .tag("ul")
                .on(div()
                    .id((id.clone(), "attached"))
                    .role(Role::List)
                    .aria_label(SharedString::from(t.attachments(attached as f64))))
                .finish({
                    let lists = lists.clone();
                    move |host| lists.root(host.observe()).into_any_element()
                })
                .children(self.comments.into_iter().map(|comment| {
                    let (lists, key, still) = (lists.clone(), comment.key(), comment.still());
                    let form_focus = form_focus.clone();
                    // Its button's focus goes to the composer, as the other attachments' does.
                    let comment = comment.then_removed(move |window, cx| {
                        if let Some(form) = &form_focus {
                            form.focus(window, cx);
                        }
                    });
                    El::new()
                        .tag("li")
                        .on(div()
                            .id((id.clone(), format!("comment-{key}")))
                            .role(Role::ListItem))
                        .finish(move |host| {
                            lists
                                .item(key, div().child(host.observe()))
                                .copy(still)
                                .into_any_element()
                        })
                        .element(comment)
                }));
            let list = list.children(p.images.iter().map(|image| {
                let item: ElementId = (id.clone(), format!("image-{}", image.id)).into();
                let shown = if image.reading {
                    El::new().element(
                        Spinner::new((item.clone(), "reading"))
                            .size(SpinnerSize::Small)
                            .label(t.reading_image(&image.name)),
                    )
                } else {
                    picture(image, &item, true)
                };
                el(&STYLES, "image")
                    .tag("li")
                    .on(div().id(item.clone()).role(Role::ListItem))
                    .finish({
                        let (lists, key) = (lists.clone(), image.id.clone());
                        let still = image_still(
                            image.clone(),
                            item.clone(),
                            on.on_remove_image
                                .is_some()
                                .then(|| t.remove_image(&image.name).into()),
                        );
                        // Moved as a whole, which its own box is not a part of.
                        move |host| {
                            lists
                                .item(key, div().child(host.observe()))
                                .copy(still)
                                .into_any_element()
                        }
                    })
                    .child(shown)
                    .when_some(on.on_remove_image.clone(), |li, remove| {
                        let image_id = image.id.clone();
                        li.element(
                            IconButton::new(
                                (item.clone(), "remove"),
                                IconName::Close,
                                t.remove_image(&image.name),
                            )
                            .dressed(|button| button.class(&STYLES, "imageRemove"))
                            .size(IconButtonSize::Small)
                            .on_click({
                                let form_focus = form_focus.clone();
                                move |_, window, cx| {
                                    remove(image_id.clone(), window, cx);
                                    if let Some(form) = &form_focus {
                                        form.focus(window, cx);
                                    }
                                }
                            }),
                        )
                    })
            }));
            list.children(p.files.iter().map(|file| {
                let item: ElementId = (id.clone(), format!("file-{}", file.id)).into();
                el(&STYLES, "file")
                    .tag("li")
                    .on(div().id(item.clone()).role(Role::ListItem))
                    .finish({
                        let (lists, key) = (lists.clone(), file.id.clone());
                        let still = file_still(
                            file.clone(),
                            item.clone(),
                            on.on_remove_file
                                .is_some()
                                .then(|| t.remove_image(&file.name).into()),
                        );
                        move |host| {
                            lists
                                .item(key, div().child(host.observe()))
                                .copy(still)
                                .into_any_element()
                        }
                    })
                    .child(el(&STYLES, "fileIcon").tag("span").map(|icon| {
                        if file.reading {
                            icon.element(
                                Spinner::new((item.clone(), "reading"))
                                    .size(SpinnerSize::Small)
                                    .label(t.reading_image(&file.name)),
                            )
                        } else {
                            icon.child(
                                El::new().tag("svg").styling(
                                    Icon::new(if file.folder {
                                        IconName::Folder
                                    } else {
                                        IconName::File
                                    })
                                    .size(13.),
                                ),
                            )
                        }
                    }))
                    .child(
                        el(&STYLES, "fileMain")
                            .tag("span")
                            .child(el(&STYLES, "fileName").tag("span").text(file.name.clone()))
                            .when_some(file.meta.clone(), |main, meta| {
                                main.child(el(&STYLES, "fileMeta").tag("span").text(meta))
                            }),
                    )
                    .when_some(on.on_remove_file.clone(), |li, remove| {
                        let file_id = file.id.clone();
                        li.child(
                            el(&STYLES, "fileRemove").element(
                                IconButton::new(
                                    (item.clone(), "remove"),
                                    IconName::Close,
                                    t.remove_image(&file.name),
                                )
                                .size(IconButtonSize::Small)
                                .on_click({
                                    let form_focus = form_focus.clone();
                                    move |_, window, cx| {
                                        remove(file_id.clone(), window, cx);
                                        if let Some(form) = &form_focus {
                                            form.focus(window, cx);
                                        }
                                    }
                                }),
                            ),
                        )
                    })
            }))
        });

        let problem = on
            .on_add_files
            .as_ref()
            .and(p.file_note.clone().filter(|note| !note.is_empty()))
            .map(|note| {
                el(&STYLES, "problem")
                    .element(Problem::new((id.clone(), "file-note"), note).size(ProblemSize::Small))
            });
        let arrived = p.dictation.as_ref().is_some_and(|d| d.arrived).then(|| {
            el(&STYLES, "imageNote")
                .tag("p")
                .text(t.dictated_away.clone())
        });

        let form = el(&STYLES, "composer")
            .tag("form")
            .when(dictating, |form| form.class(&STYLES, "recording"))
            .when(dragging, |form| {
                form.class(&STYLES, "over").child(
                    el(&STYLES, "dropping")
                        .attr("aria-hidden", "true")
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Clip).size(14.)),
                        )
                        .text(t.drop_files.clone()),
                )
            })
            .id((id.clone(), "form"))
            .when_some(
                form_focus.zip(self.history.clone()),
                |form, (focus, history)| {
                    // `tabIndex: -1`: it takes the focus it is given, and no Tab stops on it. Undo and Redo there are
                    // the history's, as they are in the field.
                    let (redo_history, undo_field, redo_field) =
                        (history.clone(), field.clone(), field.clone());
                    let (key_history, key_field, own) =
                        (history.clone(), field.clone(), focus.clone());
                    form.on(div()
                        .id((id.clone(), "form"))
                        .track_focus(&focus)
                        // The keys themselves, where the focus is the form's own: the field has its own bound.
                        .on_key_down(move |event: &KeyDownEvent, window, cx| {
                            if !own.is_focused(window) {
                                return;
                            }
                            if let Some(back) = history_key(event) {
                                cx.stop_propagation();
                                step_history(&key_history, &key_field, back, dictating, window, cx);
                            }
                        })
                        // From the menu too, where the focus is the form's own: the field takes its own first.
                        .on_action({
                            let own = focus.clone();
                            move |_: &Undo, window, cx| match own.is_focused(window) {
                                true => {
                                    step_history(&history, &undo_field, true, dictating, window, cx)
                                }
                                false => cx.propagate(),
                            }
                        })
                        .on_action({
                            let own = focus.clone();
                            move |_: &Redo, window, cx| match own.is_focused(window) {
                                true => step_history(
                                    &redo_history,
                                    &redo_field,
                                    false,
                                    dictating,
                                    window,
                                    cx,
                                ),
                                false => cx.propagate(),
                            }
                        }))
                },
            )
            .when_some(queue, |form, queue| form.child(queue))
            .when_some(problem, |form, problem| form.child(problem))
            .when_some(arrived, |form, arrived| form.child(arrived))
            .when(not_sent, |form| {
                let dismiss = finish.clone();
                form.child(
                    el(&STYLES, "problem").element(
                        Problem::new((id.clone(), "not-sent"), t.not_sent.clone())
                            .size(ProblemSize::Small)
                            .action(
                                IconButton::new(
                                    (id.clone(), "dismiss-not-sent"),
                                    IconName::Close,
                                    t.dismiss_not_sent.clone(),
                                )
                                .size(IconButtonSize::Small)
                                .on_click(move |_, window, cx| {
                                    dismiss.update(cx, |finish, _| finish.not_sent = false);
                                    window.refresh();
                                }),
                            ),
                    ),
                )
            })
            .when_some(attachments, |form, list| form.child(list))
            .child(field_el)
            .child(bar);

        let floats = (self.carried.is_some() || !self.above.is_empty() || !self.notice.is_empty())
            .then(|| {
                // What stays on the edge glides to where another's change of shape put it (`othersIn`). Told by its
                // place among as many: with one more or fewer, which is which can't be told, and nothing glides.
                let edge = edge_held((id.clone(), "floats"), window, cx);
                let held = |slot: &'static str, all: Vec<AnyElement>| {
                    let (edge, count) = (edge.clone(), all.len());
                    all.into_iter().enumerate().map(move |(at, one)| {
                        edge.held(format!("{slot}-{at}-{count}"), one)
                            .into_any_element()
                    })
                };
                let floats = el(&STYLES, "floats")
                    .attr("data-composer-floats", "")
                    .when_some(self.carried, |floats, carried| {
                        let carried = held("carried", vec![carried]);
                        floats.child(carried.fold(el(&STYLES, "carried"), El::element))
                    })
                    .when(!self.above.is_empty(), |floats| {
                        let above = held("above", self.above);
                        floats.child(above.fold(el(&STYLES, "above"), El::element))
                    })
                    .when(!self.notice.is_empty(), |floats| {
                        // Each in a box of its own, which `.notice > * + *` sets apart from the one above it.
                        let alone = self.notice.len() == 1;
                        let left = Rc::new(NoticeLeft::default());
                        let notice = held("notice", self.notice).fold(
                            el(&STYLES, "notice"),
                            |box_, line| {
                                let line = Provide::new(left.clone(), line);
                                box_.child(El::new().element(line))
                            },
                        );
                        let edge = edge.clone();
                        floats.child(notice.when(alone, |notice| {
                            notice.around(move |notice| left.leaves(&edge, notice))
                        }))
                    })
                    .when_some(
                        telling_floats((id.clone(), "telling-floats"), window, cx),
                        El::element,
                    );
                floats.around(move |floats| edge.scope(floats).into_any_element())
            });

        el(&STYLES, "stack")
            .attr("data-tray-host", "")
            .id(id.clone())
            .on(match on.on_add_files.clone() {
                None => div().id((id.clone(), "stack")),
                Some(add) => {
                    let (over_move, over_drop) = (over.clone(), over.clone());
                    div()
                        .id((id.clone(), "stack"))
                        .on_drag_move::<ExternalPaths>(move |event, window, cx| {
                            let inside = event.bounds.contains(&event.event.position);
                            if *over_move.read(cx) != inside {
                                over_move.update(cx, |over, _| *over = inside);
                                window.refresh();
                            }
                        })
                        .on_drop::<ExternalPaths>(move |paths, window, cx| {
                            over_drop.update(cx, |over, _| *over = false);
                            read_paths(
                                paths.paths().to_vec(),
                                AddedBy::Drop,
                                add.clone(),
                                window,
                                cx,
                            );
                        })
                }
            })
            .when_some(floats, |stack, floats| stack.child(floats))
            .when(machine.panel_open, |stack| {
                let (pick, active) = (machine.clone(), machine.clone());
                stack.child(
                    el(&STYLES, "tray").element(
                        CommandPanel::new(
                            (id.clone(), "commands"),
                            machine.commanding.clone(),
                            machine.rows.clone(),
                            t.commands.clone(),
                        )
                        .note(
                            machine
                                .picking
                                .as_ref()
                                .and_then(|picking| picking.source.note.clone()),
                        )
                        .active(machine.on_row)
                        .on_pick(move |row, window, cx| pick.take(&row, window, cx))
                        .on_active(move |index, window, cx| active.set_active(index, window, cx)),
                    ),
                )
            })
            .when_some(self.tray, |stack, tray| {
                // The tray sits on the composer: as it opens to ask, it takes the focus from its microphone.
                let host = Rc::new(crate::dictation_tray::TrayHost {
                    near: vec![mic_focus.clone()],
                });
                stack.child(el(&STYLES, "tray").element(Provide::new(host, tray)))
            })
            .child(form)
    }
}

/// What a send while dictating keeps: whether it waits, sending now or queued, and whether the recording had failed
/// before; and whether the last such send failed to go.
#[derive(Default)]
struct Finish {
    finishing: Option<(bool, Option<FailedRecording>)>,
    not_sent: bool,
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

/// A picture as the composer draws it: an address the app serves, or a story's.
fn drawn(src: &str) -> Option<gpui_kit::Img> {
    althar_kit::foundations::picture::addressed(src).or_else(|| svg_data(src).map(gpui_kit::img))
}

/// An image a `data:` URL holds in SVG, as the stories give one: its bytes, drawn as GPUI draws an SVG. Another kind of
/// source (a file, a remote URL) is the consumer's to read and give as one of these until the app hands images over.
fn svg_data(src: &str) -> Option<std::sync::Arc<gpui_kit::Image>> {
    let rest = src.strip_prefix("data:image/svg+xml")?;
    let (head, body) = rest.split_once(',')?;
    let bytes = if head.ends_with(";base64") {
        return None;
    } else {
        percent_decoded(body)
    };
    Some(std::sync::Arc::new(gpui_kit::Image::from_bytes(
        gpui_kit::ImageFormat::Svg,
        bytes,
    )))
}

/// `%XX` escapes undone, as a URL's text is read.
fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[at],
            bytes.get(at + 1).copied().and_then(hex),
            bytes.get(at + 2).copied().and_then(hex),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// An image attached, as it shows: itself, or a mark in its place where its source isn't one drawn here. `named`, a
/// screen reader reads it; the copy of one that goes is only seen.
fn picture(image: &ComposerImage, item: &ElementId, named: bool) -> El {
    let host = |own: &'static str| {
        div().id((item.clone(), own)).when(named, |host| {
            host.role(Role::Image).aria_label(image.name.clone())
        })
    };
    let shown = match image.src.as_deref().and_then(drawn) {
        Some(picture) => el(&STYLES, "imageThumb")
            .tag("img")
            .attr("src", image.src.clone().unwrap_or_default())
            .attr("alt", image.name.clone())
            .on(host("thumb"))
            .element(
                // Out of flow, so its own size takes no part in the box's: the box is `.imageThumb`'s.
                picture
                    .absolute()
                    .size_full()
                    .object_fit(gpui_kit::ObjectFit::Cover),
            ),
        None => el(&STYLES, "imagePlaceholder")
            .tag("span")
            .on(host("placeholder"))
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Image).size(14.)),
            ),
    };
    if named { shown.observed() } else { shown }
}

/// An image taken off, as it stood, for the list to fade.
fn image_still(
    image: ComposerImage,
    id: ElementId,
    remove: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    move |_, _| {
        let still: ElementId = (id.clone(), "still").into();
        el(&STYLES, "image")
            .tag("li")
            .id(still.clone())
            .on(div().id(still.clone()))
            .finish(|host| host.part("image").into_any_element())
            .child(picture(&image, &still, false))
            .when_some(remove.clone(), |li, label| {
                li.child(
                    el(&STYLES, "imageRemove").element(
                        IconButton::new((still.clone(), "remove"), IconName::Close, label)
                            .size(IconButtonSize::Small),
                    ),
                )
            })
            .into_any_element()
    }
}

/// A file's chip as it stood, to fade where it was once it is taken off: nothing in it answers.
fn file_still(
    file: ComposerFile,
    id: ElementId,
    remove: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    move |_, _| {
        el(&STYLES, "file")
            .tag("li")
            .id((id.clone(), "still"))
            .on(div().id((id.clone(), "still")))
            // As it goes it is the part the web's motion names by its class.
            .finish(|host| host.part("file").into_any_element())
            .child(
                el(&STYLES, "fileIcon").tag("span").child(
                    El::new().tag("svg").styling(
                        Icon::new(if file.folder {
                            IconName::Folder
                        } else {
                            IconName::File
                        })
                        .size(13.),
                    ),
                ),
            )
            .child(
                el(&STYLES, "fileMain")
                    .tag("span")
                    .child(el(&STYLES, "fileName").tag("span").text(file.name.clone()))
                    .when_some(file.meta.clone(), |main, meta| {
                        main.child(el(&STYLES, "fileMeta").tag("span").text(meta))
                    }),
            )
            .when_some(remove.clone(), |li, label| {
                li.child(
                    el(&STYLES, "fileRemove").element(
                        IconButton::new((id.clone(), "still-remove"), IconName::Close, label)
                            .size(IconButtonSize::Small),
                    ),
                )
            })
            .into_any_element()
    }
}

/// Whether a key is Undo (`Some(true)`) or Redo (`Some(false)`), as the web's `historyKey` reads one: ⌘Z and ⇧⌘Z,
/// or Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y.
fn history_key(event: &KeyDownEvent) -> Option<bool> {
    let pressed = &event.keystroke;
    if !keys::command_down(&event.keystroke.modifiers) || pressed.modifiers.alt {
        return None;
    }
    match pressed.key.as_str() {
        "z" => Some(!pressed.modifiers.shift),
        "y" if !cfg!(target_os = "macos") && !pressed.modifiers.shift => Some(false),
        _ => None,
    }
}

/// Undo or Redo, as the composer's history has them: the words put back in the field, the caret where it was, and the
/// consumer told; an attachment's step is the consumer's own to put back.
fn step_history(
    history: &SharedHistory,
    field: &Entity<Field>,
    back: bool,
    dictating: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let mut put = None;
    {
        let mut history = history.borrow_mut();
        let mut take = |words: &history::ComposerWords| put = Some(words.clone());
        // While dictation writes into the field its words stay as they are, for what is said to land where it was
        // meant to: an attachment alone is put back.
        let put: Option<&mut dyn FnMut(&history::ComposerWords)> =
            if dictating { None } else { Some(&mut take) };
        if back {
            history.undo(put, cx);
        } else {
            history.redo(put, cx);
        }
    }
    if let Some(words) = put {
        put_words(field, words, false, window, cx);
    }
    window.refresh();
}

/// What `A` changes in the field is a step of its own, never joined to the typing before it, as a paste is on the web.
fn whole_step<A: gpui_kit::Action>(host: Stateful<Div>, field: &Entity<Field>) -> Stateful<Div> {
    let field = field.clone();
    host.capture_action(move |_: &A, window, cx| {
        field.update(cx, |kept, _| kept.whole = true);
        // Where it changed nothing, what is typed next is typing all the same.
        let field = field.clone();
        window.on_next_frame(move |_, cx| field.update(cx, |kept, _| kept.whole = false));
        cx.propagate();
    })
}

/// Puts words in the field from outside its typing (a command, a pick, Undo), the caret or selection where they say,
/// and tells the consumer; `record`, as a step of the history of their own, which typing on doesn't join.
fn put_words(
    field: &Entity<Field>,
    words: history::ComposerWords,
    record: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let (state, on_change) = {
        let kept = field.read(cx);
        (kept.state.clone(), kept.on_change.clone())
    };
    field.update(cx, |kept, _| {
        let before = std::mem::replace(&mut kept.last, words.clone());
        if let (true, Some(history)) = (record, &kept.history) {
            history.borrow_mut().wrote(before, words.clone(), None);
        }
    });
    state.update(cx, |input, cx| {
        input.set_value(words.text.clone(), window, cx);
        input.set_selected_range(words.start..words.end, cx);
    });
    if let Some(on) = on_change {
        on(words.text.into(), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_url_is_read_back_to_its_bytes() {
        assert_eq!(percent_decoded("%3Csvg%20x%3D%221%22%3E"), b"<svg x=\"1\">");
        assert_eq!(percent_decoded("100%"), b"100%");
        assert!(svg_data("data:image/svg+xml;charset=utf-8,%3Csvg%2F%3E").is_some());
        assert!(svg_data("data:image/png;base64,AAAA").is_none());
    }

    #[test]
    fn the_keys_are_the_systems() {
        let t = text();
        assert!(!t.stop_key.is_empty());
        assert!(!t.send_now_key.is_empty());
    }
}
