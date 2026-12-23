//! `chrome/TerminalView`: where a terminal is drawn: its session put in place, and its find bar over its corner,
//! opened by the find key from inside it, as an editor's is. The session outlives the view: a view that goes takes it
//! out of the page, and the next one puts it back as it was.
//!
//! The web's session is xterm.js (`TerminalView/session.ts`), which has no native counterpart in the kit: a terminal
//! emulator is the window's, not a part's. What the view needs of one is [`TerminalBackend`]: what it finds, where it
//! is drawn, and which of its keys the terminal answers itself ([`action_of`], [`mac_key_of`], [`quoted_path`] are
//! `session.ts`' own functions, which the status line's tests hold). The web fits the terminal to its room with a
//! `ResizeObserver`; here the backend draws itself into the host's box ([`TerminalBackend::host`]) and fits itself
//! as that box changes.
//!
//! Differences from the web: the find field takes focus as the bar opens but doesn't select what it holds (so the
//! first key typed adds to the selection's first line, where the web's replaces it).

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    foundations::{
        IconName,
        keys::{chord, keys},
    },
    observe::Observe as _,
    primitives::{Align, Field, IconButton, IconButtonSize, Placement, Pressable},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, RenderOnce, Role,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};

static STYLES: Module = Module::new("chrome/TerminalView/TerminalView.module.css");

/// How a find matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// How many matches there are, and which is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindResults {
    /// Which one is chosen, from 0; none is -1.
    pub index: i32,
    pub count: usize,
}

impl Default for FindResults {
    fn default() -> FindResults {
        FindResults {
            index: -1,
            count: 0,
        }
    }
}

/// What a terminal emulator gives the view.
pub trait TerminalBackend {
    /// What is selected in it.
    fn selection(&self) -> String;
    /// Finds `words` as `options` say, and whether it found any.
    fn find(&self, words: &str, options: FindOptions) -> bool;
    /// The next match, or the one before; whether there was one.
    fn find_again(&self, options: FindOptions, backward: bool) -> bool;
    /// Find is over: what it marked is cleared.
    fn end_find(&self);
    /// Gives it the keys.
    fn focus(&self, window: &mut Window, cx: &mut App);
    /// What fills the host: the terminal as it is drawn now.
    fn host(&self, window: &mut Window, cx: &mut App) -> AnyElement;
}

/// A terminal as the window keeps it: its backend, and what passes between it and the view.
#[derive(Clone)]
pub struct TerminalSession {
    backend: Rc<dyn TerminalBackend>,
    /// Find was asked for by its key: the view opens its bar.
    find_asked: Rc<Cell<bool>>,
    /// How many matches there are, and which is chosen, as they change.
    results: Rc<Cell<FindResults>>,
}

/// What a backend tells its session of finding, held by the backend itself (which the session holds in turn).
#[derive(Clone, Default)]
pub struct FindHand {
    find_asked: Rc<Cell<bool>>,
    results: Rc<Cell<FindResults>>,
}

impl FindHand {
    /// As [`TerminalSession::ask_find`].
    pub fn ask_find(&self) {
        self.find_asked.set(true);
    }

    /// As [`TerminalSession::set_results`].
    pub fn set_results(&self, results: FindResults) {
        self.results.set(results);
    }
}

impl TerminalSession {
    pub fn new(backend: Rc<dyn TerminalBackend>) -> TerminalSession {
        TerminalSession {
            backend,
            find_asked: Rc::default(),
            results: Rc::default(),
        }
    }

    /// A session whose backend tells of finding through `hand`.
    pub fn found_by(backend: Rc<dyn TerminalBackend>, hand: FindHand) -> TerminalSession {
        TerminalSession {
            backend,
            find_asked: hand.find_asked,
            results: hand.results,
        }
    }

    /// The terminal answered the find key: the view opens its bar, or takes it back to the field if it is open.
    pub fn ask_find(&self) {
        self.find_asked.set(true);
    }

    /// What the backend found, as it changes.
    pub fn set_results(&self, results: FindResults) {
        self.results.set(results);
    }
}

// ---- The keys a terminal answers itself ----

/// A key as a terminal hears it: its name as a browser says it (`ArrowLeft`, `c`) and which modifiers are down.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyPress {
    pub key: String,
    pub meta: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
}

/// What a pressed key sends where the shell needs an editor's own keys on a Mac; none for what the terminal sends
/// itself.
pub fn mac_key_of(event: &KeyPress) -> Option<&'static str> {
    if event.ctrl || event.shift {
        return None;
    }
    if event.meta && !event.alt {
        match event.key.as_str() {
            "ArrowLeft" => return Some("\x01"),
            "ArrowRight" => return Some("\x05"),
            "Backspace" => return Some("\x15"),
            _ => {}
        }
    }
    if event.alt && !event.meta {
        match event.key.as_str() {
            "ArrowLeft" => return Some("\x1bb"),
            "ArrowRight" => return Some("\x1bf"),
            "Backspace" => return Some("\x1b\x7f"),
            _ => {}
        }
    }
    None
}

/// A path as a shell reads it, typed for a dropped file: quoted where it has anything a shell would split or expand.
pub fn quoted_path(path: &str, system: &str) -> String {
    let plain = |allowed: &str| {
        !path.is_empty()
            && path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || allowed.contains(c))
    };
    if system == "win32" {
        if plain("@%+=:,./\\-") {
            path.to_string()
        } else {
            format!("\"{path}\"")
        }
    } else if plain("@%+=:,./-") {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// The shortcuts the terminal answers itself, rather than sending them to the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalAction {
    Copy,
    Paste,
    SelectAll,
    Clear,
    Find,
}

/// Which of them a key is, on the system's keys (`darwin`, `win32`, `linux`); none for a key the shell gets.
pub fn action_of(event: &KeyPress, system: &str, selected: bool) -> Option<TerminalAction> {
    let key = event.key.to_lowercase();
    if event.alt {
        return None;
    }
    if system == "darwin" {
        if !event.meta || event.ctrl || event.shift {
            return None;
        }
        return match key.as_str() {
            "c" => selected.then_some(TerminalAction::Copy),
            "a" => Some(TerminalAction::SelectAll),
            "k" => Some(TerminalAction::Clear),
            "f" => Some(TerminalAction::Find),
            _ => None,
        };
    }
    if !event.ctrl || event.meta {
        return None;
    }
    if event.shift {
        return match key.as_str() {
            "c" => Some(TerminalAction::Copy),
            "v" => Some(TerminalAction::Paste),
            "a" => Some(TerminalAction::SelectAll),
            "f" => Some(TerminalAction::Find),
            _ => None,
        };
    }
    // On Windows, as in its own terminal: Ctrl+C copies what is chosen, else interrupts; Ctrl+V pastes.
    if system == "win32" {
        return match key.as_str() {
            "c" if selected => Some(TerminalAction::Copy),
            "v" => Some(TerminalAction::Paste),
            _ => None,
        };
    }
    None
}

/// The key that opens find, as the system draws it.
pub fn find_key() -> String {
    althar_kit::foundations::keys::mod_key("F")
}

// ---- The view ----

/// Where a terminal is drawn: `TerminalView::new("terminal", session).auto_focus(true)`.
#[derive(IntoElement)]
pub struct TerminalView {
    id: ElementId,
    session: TerminalSession,
    auto_focus: bool,
    style: StyleRefinement,
}

/// How its holder places it (`className`): a drawer gives it its whole height.
impl Styled for TerminalView {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl TerminalView {
    pub fn new(id: impl Into<ElementId>, session: TerminalSession) -> TerminalView {
        TerminalView {
            id: id.into(),
            session,
            auto_focus: false,
            style: StyleRefinement::default(),
        }
    }

    /// Takes the keys as it shows.
    pub fn auto_focus(mut self, auto_focus: bool) -> TerminalView {
        self.auto_focus = auto_focus;
        self
    }
}

impl RenderOnce for TerminalView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let finding = window.use_keyed_state((id.clone(), "finding"), cx, |_, _| false);
        // Focus goes to the terminal as it is first shown, when it takes the keys.
        let placed = window.use_keyed_state((id.clone(), "placed"), cx, |_, _| false);
        if !*placed.read(cx) {
            placed.update(cx, |placed, _| *placed = true);
            if self.auto_focus {
                self.session.backend.focus(window, cx);
            }
        }
        let asked = self.session.find_asked.get();
        if asked && !*finding.read(cx) {
            self.session.find_asked.set(false);
            finding.update(cx, |finding, _| *finding = true);
        }
        let host = self.session.backend.host(window, cx);
        let bar = (*finding.read(cx)).then(|| {
            let (session, off) = (self.session.clone(), finding.clone());
            FindBar {
                id: (id.clone(), "find").into(),
                session: session.clone(),
                on_close: Rc::new(move |window, cx| {
                    off.update(cx, |finding, _| *finding = false);
                    session.backend.end_find();
                    session.backend.focus(window, cx);
                    window.refresh();
                }),
            }
        });
        el(&STYLES, "view")
            .id(id)
            .refine(&self.style)
            .child(el(&STYLES, "host").element(host))
            .when_some(bar, |view, bar| view.element(bar))
    }
}

/// Find, over the top right corner of the terminal.
#[derive(IntoElement)]
struct FindBar {
    id: ElementId,
    session: TerminalSession,
    on_close: crate::OnPress,
}

impl RenderOnce for FindBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.terminal_view;
        let (id, session) = (self.id.clone(), self.session.clone());
        let first = session
            .backend
            .selection()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        let typed = window.use_keyed_state((id.clone(), "words"), cx, {
            let first = first.clone();
            move |_, _| first
        });
        let options =
            window.use_keyed_state((id.clone(), "options"), cx, |_, _| FindOptions::default());
        let focus =
            window.use_keyed_state((id.clone(), "focus"), cx, |_, _| Rc::new(Cell::new(true)));
        // Asked again while open: back to the field.
        if session.find_asked.replace(false) {
            focus.read(cx).set(true);
        }
        let (words_now, options_now) = (typed.read(cx).clone(), *options.read(cx));
        // Found again as the words or how they match change.
        let found = window.use_keyed_state((id.clone(), "found"), cx, |_, _| {
            None::<(String, FindOptions)>
        });
        if found.read(cx).as_ref() != Some(&(words_now.clone(), options_now)) {
            found.update(cx, |found, _| {
                *found = Some((words_now.clone(), options_now))
            });
            session.backend.find(&words_now, options_now);
        }
        let results = session.results.get();

        let keys_of = {
            let (session, close, held) = (session.clone(), self.on_close.clone(), options.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = &event.keystroke;
                match key.key.as_str() {
                    "escape" => {
                        window.prevent_default();
                        cx.stop_propagation();
                        close(window, cx);
                    }
                    "enter" => {
                        window.prevent_default();
                        cx.stop_propagation();
                        let options = *held.read(cx);
                        session.backend.find_again(options, key.modifiers.shift);
                    }
                    _ => {}
                }
            }
        };
        let field = Field::new((id.clone(), "field"))
            .aria_label(t.find_label)
            .placeholder(t.find)
            .default_value(first)
            .focus_when(focus.read(cx).clone())
            .on_change({
                let typed = typed.clone();
                move |value, window, cx| {
                    typed.update(cx, |typed, _| *typed = value.to_string());
                    window.refresh();
                }
            })
            .shadow(Vec::new());

        let mut toggle = |name: &'static str,
                          label: &'static str,
                          on: bool,
                          face: El,
                          flip: fn(&mut FindOptions)| {
            let options = options.clone();
            let (root, pointer) = Pressable {
                on_click: Some(Rc::new(move |_, window, cx| {
                    options.update(cx, |options, _| flip(options));
                    window.refresh();
                })),
                pressed: Some(on),
                description: Some(label.into()),
                ..Pressable::new((id.clone(), name).into(), label.into(), Default::default())
            }
            .build(window, cx);
            el(&STYLES, if on { "toggle on" } else { "toggle" })
                .tag("button")
                .id((id.clone(), name))
                .pointer(pointer)
                .attr("aria-pressed", on.to_string())
                .attr("title", label)
                .on(root)
                .finish(|button| button.aria(Aria::default()).observe().into_any_element())
                .child(face)
        };
        let case = toggle(
            "case",
            t.case_sensitive,
            options_now.case_sensitive,
            El::new().text("Aa"),
            |options| options.case_sensitive = !options.case_sensitive,
        );
        let word = toggle(
            "word",
            t.whole_word,
            options_now.whole_word,
            el(&STYLES, "word").tag("span").text("ab"),
            |options| options.whole_word = !options.whole_word,
        );
        let regex = toggle(
            "regex",
            t.regex,
            options_now.regex,
            El::new().text(".*"),
            |options| options.regex = !options.regex,
        );
        let count = if words_now.is_empty() {
            String::new()
        } else if results.count == 0 {
            t.none.to_string()
        } else if results.index < 0 {
            t.many(results.count as f64)
        } else {
            t.of(f64::from(results.index), results.count as f64)
        };
        let none = !words_now.is_empty() && results.count == 0;
        let again = |backward: bool, label: &'static str, icon: IconName, kbd: String| {
            let (session, options) = (session.clone(), options.clone());
            IconButton::new((id.clone(), label), icon, label)
                .size(IconButtonSize::Small)
                .kbd(kbd)
                .tooltip(Some(Placement::Above))
                .disabled(results.count == 0)
                .on_click(move |_, window, cx| {
                    let options = *options.read(cx);
                    session.backend.find_again(options, backward);
                    window.refresh();
                })
        };
        let close = self.on_close.clone();
        el(&STYLES, "find")
            .tag("div")
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::Search)
                .aria_label(t.find_label)
                .capture_key_down(keys_of))
            .observed()
            .child(el(&STYLES, "field").tag("input").styling(field))
            .child(
                el(&STYLES, "options")
                    .tag("span")
                    .child(case)
                    .child(word)
                    .child(regex),
            )
            .child(
                el(&STYLES, if none { "count none" } else { "count" })
                    .tag("span")
                    .attr("aria-live", "polite")
                    .element(althar_kit::aria::says((id.clone(), "count"), count.clone()))
                    .text(count),
            )
            .element(again(
                true,
                t.previous,
                IconName::Up,
                chord(&[keys().shift, keys().enter]),
            ))
            .element(again(
                false,
                t.next,
                IconName::Down,
                keys().enter.to_string(),
            ))
            .element(
                IconButton::new((id.clone(), "close"), IconName::Close, t.close_find)
                    .size(IconButtonSize::Small)
                    .kbd(t.close_find_key)
                    .tooltip(Some(Placement::Above))
                    .tooltip_align(Align::End)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::ParentElement as _;

    use super::*;
    use crate::offline::harness;

    /// A terminal that says what it was asked.
    #[derive(Default)]
    struct Recording {
        selected: String,
        finds: RefCell<Vec<(String, FindOptions)>>,
        again: RefCell<Vec<(FindOptions, bool)>>,
        ended: Cell<usize>,
        focused: Cell<usize>,
    }

    impl TerminalBackend for Recording {
        fn selection(&self) -> String {
            self.selected.clone()
        }

        fn find(&self, words: &str, options: FindOptions) -> bool {
            self.finds.borrow_mut().push((words.to_string(), options));
            true
        }

        fn find_again(&self, options: FindOptions, backward: bool) -> bool {
            self.again.borrow_mut().push((options, backward));
            true
        }

        fn end_find(&self) {
            self.ended.set(self.ended.get() + 1);
        }

        fn focus(&self, _: &mut Window, _: &mut App) {
            self.focused.set(self.focused.get() + 1);
        }

        fn host(&self, _: &mut Window, _: &mut App) -> AnyElement {
            div().child("terminal output").into_any_element()
        }
    }

    fn view(
        backend: &Rc<Recording>,
        auto_focus: bool,
    ) -> (
        TerminalSession,
        impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) {
        let session = TerminalSession::new(backend.clone());
        let shown = session.clone();
        (session, move |_, _| {
            div()
                .w(gpui_kit::px(900.))
                .h(gpui_kit::px(400.))
                .flex()
                .flex_col()
                .child(TerminalView::new("terminal", shown.clone()).auto_focus(auto_focus))
                .into_any_element()
        })
    }

    fn click(cx: &mut gpui_kit::VisualTestContext, role: Role, name: &str) {
        let node = harness::node(cx, role, name);
        harness::click(harness::middle(&node), cx);
    }

    /// Finds terminal output, changes the match options, and gives the keys back to the terminal on Escape.
    #[test]
    fn finds_output_changes_options_and_returns_focus_on_escape() {
        let backend = Rc::new(Recording {
            selected: "first line\nsecond line".into(),
            ..Recording::default()
        });
        let mut app = harness::app();
        let (session, draw) = view(&backend, false);
        let cx = harness::open(&mut app, draw);
        assert!(harness::texts(cx).iter().any(|t| t == "terminal output"));
        // Not taking the keys until asked.
        assert_eq!(backend.focused.get(), 0);
        session.ask_find();
        harness::frame(cx);
        harness::frame(cx);
        harness::node(cx, Role::Search, "Find in the terminal");
        let field = harness::node(cx, Role::TextInput, "Find in the terminal");
        assert_eq!(
            field.node.value().map(str::to_string),
            Some("first line".into())
        );
        assert_eq!(
            backend
                .finds
                .borrow()
                .last()
                .map(|(words, _)| words.as_str()),
            Some("first line")
        );
        // Nothing found yet.
        assert!(harness::texts(cx).iter().any(|t| t == "No results"));
        assert!(
            harness::node(cx, Role::Button, "Next match")
                .node
                .is_disabled()
        );

        for name in ["Match case", "Match whole word", "Use regular expression"] {
            click(cx, Role::Button, name);
        }
        let all = FindOptions {
            case_sensitive: true,
            whole_word: true,
            regex: true,
        };
        assert_eq!(
            backend.finds.borrow().last().map(|(_, options)| *options),
            Some(all)
        );

        session.set_results(FindResults {
            index: -1,
            count: 2,
        });
        harness::frame(cx);
        assert!(harness::texts(cx).iter().any(|t| t == "2 found"));
        session.set_results(FindResults { index: 0, count: 2 });
        harness::frame(cx);
        assert!(harness::texts(cx).iter().any(|t| t == "1 of 2"));
        click(cx, Role::Button, "Next match");
        assert_eq!(backend.again.borrow().last(), Some(&(all, false)));
        harness::keys("shift-enter", cx);
        assert_eq!(backend.again.borrow().last(), Some(&(all, true)));
        click(cx, Role::Button, "Previous match");
        assert_eq!(backend.again.borrow().len(), 3);

        // Asked again while open: back to the field. Escape closes the bar and gives the keys back.
        session.ask_find();
        harness::frame(cx);
        harness::keys("escape", cx);
        assert!(
            harness::nodes(cx)
                .iter()
                .all(|n| n.node.role() != Role::Search)
        );
        assert_eq!(backend.ended.get(), 1);
        assert_eq!(backend.focused.get(), 1);
    }

    /// It takes the keys as it shows, when it is asked to.
    #[test]
    fn takes_the_keys_as_it_shows_when_asked_to() {
        let backend = Rc::new(Recording::default());
        let mut app = harness::app();
        let (_, draw) = view(&backend, true);
        harness::open(&mut app, draw);
        assert_eq!(backend.focused.get(), 1);
    }

    fn key(key: &str, meta: bool, alt: bool, ctrl: bool, shift: bool) -> KeyPress {
        KeyPress {
            key: key.into(),
            meta,
            alt,
            ctrl,
            shift,
        }
    }

    /// Copies, pastes, selects all, clears and finds with each system's keys, and leaves the rest to the shell.
    #[test]
    fn answers_its_own_keys_by_each_systems() {
        use TerminalAction::*;
        let c = |meta, ctrl, shift| key("c", meta, false, ctrl, shift);
        assert_eq!(
            action_of(&c(true, false, false), "darwin", true),
            Some(Copy)
        );
        assert_eq!(action_of(&c(true, false, false), "darwin", false), None);
        assert_eq!(
            action_of(&key("k", true, false, false, false), "darwin", false),
            Some(Clear)
        );
        assert_eq!(
            action_of(&key("f", true, false, false, false), "darwin", false),
            Some(Find)
        );
        assert_eq!(
            action_of(&key("a", true, false, false, false), "darwin", false),
            Some(SelectAll)
        );
        // ⌘V is the Edit menu's paste, which the terminal takes as it comes.
        assert_eq!(
            action_of(&key("v", true, false, false, false), "darwin", false),
            None
        );
        assert_eq!(action_of(&c(false, true, false), "darwin", true), None);
        assert_eq!(
            action_of(&key("C", false, false, true, true), "linux", false),
            Some(Copy)
        );
        assert_eq!(
            action_of(&key("V", false, false, true, true), "linux", false),
            Some(Paste)
        );
        assert_eq!(action_of(&c(false, true, false), "linux", true), None);
        assert_eq!(action_of(&c(false, true, false), "win32", true), Some(Copy));
        assert_eq!(action_of(&c(false, true, false), "win32", false), None);
        assert_eq!(
            action_of(&key("v", false, false, true, false), "win32", false),
            Some(Paste)
        );
        assert_eq!(
            action_of(&key("f", false, false, true, true), "win32", false),
            Some(Find)
        );
    }

    /// Moves a word or a line at a time, and deletes them, as a Mac's editors do.
    #[test]
    fn moves_and_deletes_a_word_or_a_line_at_a_time_on_a_mac() {
        assert_eq!(
            mac_key_of(&key("ArrowLeft", true, false, false, false)),
            Some("\x01")
        );
        assert_eq!(
            mac_key_of(&key("ArrowRight", true, false, false, false)),
            Some("\x05")
        );
        assert_eq!(
            mac_key_of(&key("Backspace", true, false, false, false)),
            Some("\x15")
        );
        assert_eq!(
            mac_key_of(&key("ArrowLeft", false, true, false, false)),
            Some("\x1bb")
        );
        assert_eq!(
            mac_key_of(&key("ArrowRight", false, true, false, false)),
            Some("\x1bf")
        );
        assert_eq!(
            mac_key_of(&key("Backspace", false, true, false, false)),
            Some("\x1b\x7f")
        );
        assert_eq!(
            mac_key_of(&key("ArrowLeft", false, false, false, false)),
            None
        );
        assert_eq!(
            mac_key_of(&key("ArrowLeft", true, false, false, true)),
            None
        );
    }

    /// Types a dropped file's path as its shell reads it.
    #[test]
    fn types_a_dropped_files_path_as_its_shell_reads_it() {
        assert_eq!(
            quoted_path("/Users/me/app/src/index.ts", "darwin"),
            "/Users/me/app/src/index.ts"
        );
        assert_eq!(
            quoted_path("/Users/me/My Files/it's.png", "darwin"),
            "'/Users/me/My Files/it'\\''s.png'"
        );
        assert_eq!(
            quoted_path("C:\\Users\\me\\My Files\\a.txt", "win32"),
            "\"C:\\Users\\me\\My Files\\a.txt\""
        );
    }
}
