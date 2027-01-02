//! `composer/Composer`: the one composer, for the project conversation and for a task. Two rows: what you are writing,
//! then where it goes. Enter sends, Shift+Enter breaks the line. The lower row holds what the consumer puts there, the
//! model picker and the context meter, quiet until you look. What is attached waits above the field, an image drawn
//! small and anything else as a chip, and goes with what is sent; what was sent while the agent worked waits in a
//! queue above that; what floats on the composer's top edge (`above`, `notice`, `carried`) sits over the end of the
//! thread.
//!
//! The field is gpui-base's `Textarea`, which edits, selects, scrolls and takes an input method's marked text as a
//! browser's textarea does; the frame round it carries the textbox's role, name and value.

mod added;
mod arriving;
mod attached;
mod commanding;
mod dictating;
mod field;
mod floats;
pub mod history;
mod queue;
pub mod quote;
#[cfg(test)]
#[path = "tests.rs"]
mod web_tests;

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::{focus_as_drawn, focus_handle},
    css::{El, Module, el},
    dom::refocus,
    forced::{self, Forced, Kind},
    foundations::{
        Icon, IconName,
        keys::{self, keys, mod_key},
    },
    observe::{Observe as _, ObservePart as _},
    primitives::provide::Provide,
    primitives::{IconButton, IconButtonSize, IconButtonTone, Kbd, Problem, ProblemSize, Tooltip},
    theme::colour,
};
use althar_words::{args::KitComposerComposerKeys, types::ComposerText, words};
use gpui_kit::{
    AnyElement, App, ElementId, ExternalPaths, Focusable as _, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Window,
    base::input::{
        Cut, DeleteToBeginningOfLine, DeleteToEndOfLine, DeleteToNextWordEnd,
        DeleteToPreviousWordStart, Escape, IndentInline, InputEditorStyle, MoveDown, MoveUp,
        OutdentInline, Paste, Redo, Textarea, Undo,
    },
    div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    commands::{CommandPanel, CommandState, ComposerCommand, PickSource},
    comments::CommentChip,
};

pub use added::{AddedBy, AddedFile, OnAddFiles};
use added::{pasted, read_paths};
use arriving::arriving;
use attached::{Attached, attachments};
pub use attached::{ComposerFile, ComposerImage};
use commanding::command_words;
pub use dictating::{Dictation, DictationInput, FailedRecording};
use dictating::{inputs, mic, recording};
pub use field::{ComposerField, TakesFocus};
use field::{Field, history_key, put_words, step_history, whole_step};
pub(crate) use floats::NoticeLeft;
use floats::{Floating, floats};
pub use queue::QueuedMessage;
use queue::queue;

static STYLES: Module = Module::new("composer/Composer/Composer.module.css");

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

/// The field's own letters where others are drawn over them. The field takes none at all for a colour it wasn't given, and
/// draws its own.
const CLEAR: Hsla = Hsla {
    h: 0.,
    s: 0.,
    l: 0.,
    a: 0.0001,
};

/// The composer's words, with its keys as the system draws them.
pub fn text() -> ComposerText {
    words().kit.composer.composer(&KitComposerComposerKeys {
        stop: &mod_key("."),
        send_now: &mod_key(keys().enter),
    })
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
        let field = Field::of(
            &id,
            &p.value,
            &placeholder_now,
            on.on_change.clone(),
            self.history.as_ref(),
            window,
            cx,
        );
        let state = field.read(cx).state.clone();
        // The words still arriving while dictating: drawn over the field, faint where they will land, with what is
        // written around them, while the field's own text goes clear under them (`.under`).
        let recording_now = p.dictation.as_ref().is_some_and(|d| d.elapsed.is_some());
        let interim = p
            .dictation
            .as_ref()
            .and_then(|d| d.interim.clone())
            .filter(|interim| !interim.is_empty());
        state.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle {
                foreground: if interim.is_some() {
                    CLEAR
                } else {
                    colour(theme.t_1)
                },
                // `.recording textarea::placeholder`: Listening… in the second ink; clear under the words arriving.
                muted_foreground: if interim.is_some() {
                    CLEAR
                } else {
                    colour(if recording_now { theme.t_2 } else { theme.t_3 })
                },
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                diagnostics: althar_kit::spelling::marks(),
                ..InputEditorStyle::default()
            });
        });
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
                    foreground: CLEAR,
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
                    host.capture_action(move |_: &Paste, window, cx| pasted(&add, window, cx))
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

        let arriving = arriving(&id, interim, &p, window, cx);
        let command_words = picked_command
            .as_ref()
            .map(|picked| command_words(&typed, picked));
        // The picks in the words, each a chip, drawn over the field's own letters, which go clear under them.
        let picked_words = (!machine.picked.is_empty()).then(|| {
            crate::picked_words::PickedWords::new(typed.clone(), machine.picked.clone())
                .class(&STYLES, "pickedWords")
                .el()
        });
        let field_el = el(&STYLES, "field")
            .on(arriving.under)
            .when_some(arriving.words, |field, words| field.child(words))
            .when_some(arriving.following, El::element)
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

        let recording = p.dictation.as_ref().and_then(|d| {
            recording(
                &id,
                d,
                on.on_stop_dictation.clone(),
                self.rec_forced,
                window,
                cx,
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
        let mic = p
            .dictation
            .as_ref()
            .filter(|d| d.elapsed.is_none())
            .map(|d| mic(&id, d, &on, &mic_focus));

        let inputs = p
            .dictation
            .as_ref()
            .zip(on.on_choose_input.clone())
            .map(|(d, choose)| {
                inputs(
                    &id,
                    d,
                    choose,
                    on.on_open_inputs.clone(),
                    self.inputs_forced,
                )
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

        let queue = queue(&id, &p.queued, &on);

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
        let attachments = attachments(
            &id,
            Attached {
                comments: self.comments,
                images: &p.images,
                files: &p.files,
            },
            &on,
            form_focus.as_ref(),
            over_them,
            window,
            cx,
        );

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

        let floats = floats(
            &id,
            Floating {
                carried: self.carried,
                above: self.above,
                notice: self.notice,
            },
            window,
            cx,
        );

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_are_the_systems() {
        let t = text();
        assert!(!t.stop_key.is_empty());
        assert!(!t.send_now_key.is_empty());
    }
}
