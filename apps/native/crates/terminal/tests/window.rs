//! A terminal in a window: what is typed goes to the shell, what the shell prints is drawn, it fits its place, and its
//! own keys and mouse do what the web's do.

use std::cell::RefCell;
use std::rc::Rc;

use althar_kit_chrome::terminal_view::{TerminalAction, TerminalView};
use althar_terminal::{Options, Terminal};
use gpui_kit::{
    ClipboardItem, Context, IntoElement, Modifiers, MouseButton, ParentElement as _, Pixels, Point,
    Render, Styled as _, TestAppContext, VisualTestContext, Window, div, point, px, size,
};

struct Shown(Terminal);

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            TerminalView::new("terminal", self.0.session())
                .auto_focus(true)
                .h_full(),
        )
    }
}

type Told<T> = Rc<RefCell<Vec<T>>>;

struct Hears {
    terminal: Terminal,
    typed: Told<String>,
    sized: Told<(usize, usize)>,
    opened: Told<String>,
}

fn shown(cx: &mut TestAppContext) -> (Hears, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        althar_kit::init(cx);
    });
    let typed: Told<String> = Rc::default();
    let sized: Told<(usize, usize)> = Rc::default();
    let opened: Told<String> = Rc::default();
    let (types, sizes, opens) = (typed.clone(), sized.clone(), opened.clone());
    let options = Options {
        on_data: Rc::new(move |data, _| types.borrow_mut().push(data.to_owned())),
        on_resize: Rc::new(move |cols, rows, _| sizes.borrow_mut().push((cols, rows))),
        on_link: Some(Rc::new(move |url, _, _| {
            opens.borrow_mut().push(url.to_owned())
        })),
    };
    let terminal = cx.update(|cx| Terminal::new(options, cx));
    let view = terminal.clone();
    let (_, cx) = cx.add_window_view(|_, _| Shown(view));
    cx.simulate_resize(size(px(620.), px(210.)));
    cx.run_until_parked();
    let hears = Hears {
        terminal,
        typed,
        sized,
        opened,
    };
    (hears, cx)
}

impl Hears {
    fn print(&self, text: &str, cx: &mut VisualTestContext) {
        cx.update(|_, cx| self.terminal.write(text, cx));
        cx.run_until_parked();
    }

    fn act(&self, action: TerminalAction, cx: &mut VisualTestContext) {
        cx.update(|_, cx| self.terminal.act(action, cx));
        cx.run_until_parked();
    }

    fn typed(&self) -> String {
        self.typed.borrow_mut().drain(..).collect()
    }

    /// A point over a cell of the first row, by its column and how far into it.
    fn over(&self, col: f32) -> Point<Pixels> {
        let cols = self.terminal.size().0 as f32;
        // The view is 12 in from the left, and leaves the scrollbar's 8 at the right.
        let cell = ((620. - 12. - 8.) / cols * 2.).floor() / 2.;
        point(px(12. + cell * col), px(6. + 5.))
    }
}

fn copied(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

#[gpui_kit::test]
fn it_fits_its_place_and_says_so_once(cx: &mut TestAppContext) {
    let (hears, cx) = shown(cx);
    let (cols, rows) = *hears.sized.borrow().last().unwrap();
    assert_eq!(hears.terminal.size(), (cols, rows));
    assert!(
        (60..=100).contains(&cols) && (8..=12).contains(&rows),
        "{cols} by {rows}"
    );
    let told = hears.sized.borrow().len();
    hears.print("hello", cx);
    assert_eq!(
        hears.sized.borrow().len(),
        told,
        "printing isn't a new size"
    );
    assert_eq!(hears.terminal.rows()[0], "hello");
}

#[gpui_kit::test]
fn what_is_typed_is_the_shells(cx: &mut TestAppContext) {
    let (hears, cx) = shown(cx);
    cx.simulate_input("ls -a");
    assert_eq!(hears.typed(), "ls -a");
    // The window's root would move the focus by Tab, and copy by Ctrl+C.
    cx.simulate_keystrokes("tab enter up ctrl-d escape");
    assert_eq!(hears.typed(), "\t\r\x1b[A\x04\x1b");
    cx.simulate_keystrokes("ctrl-c");
    assert_eq!(hears.typed(), "\x03");
}

#[gpui_kit::test]
fn what_is_selected_is_copied_and_typing_lets_it_go(cx: &mut TestAppContext) {
    let (hears, cx) = shown(cx);
    hears.print("one two\r\nthree", cx);
    let none = Modifiers::default();
    cx.simulate_mouse_down(hears.over(0.1), MouseButton::Left, none);
    cx.simulate_mouse_move(hears.over(2.9), MouseButton::Left, none);
    cx.simulate_mouse_up(hears.over(2.9), MouseButton::Left, none);
    hears.act(TerminalAction::Copy, cx);
    assert_eq!(copied(cx).as_deref(), Some("one"));
    cx.simulate_input("x");
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("kept".into())));
    hears.act(TerminalAction::Copy, cx);
    assert_eq!(copied(cx).as_deref(), Some("kept"), "nothing is selected");
}

#[gpui_kit::test]
fn a_paste_is_said_to_be_one_where_the_shell_asked(cx: &mut TestAppContext) {
    let (hears, cx) = shown(cx);
    hears.print("\x1b[?2004h", cx);
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("a\nb".into())));
    hears.act(TerminalAction::Paste, cx);
    assert_eq!(hears.typed(), "\x1b[200~a\rb\x1b[201~");
}

#[gpui_kit::test]
fn a_link_opens_with_the_primary_key_held_alone(cx: &mut TestAppContext) {
    let (hears, cx) = shown(cx);
    hears.print("at http://localhost:5173/a now", cx);
    let on = hears.over(8.5);
    cx.simulate_click(on, Modifiers::default());
    assert!(hears.opened.borrow().is_empty());
    let held = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(on, held);
    assert_eq!(*hears.opened.borrow(), ["http://localhost:5173/a"]);
}

#[gpui_kit::test]
fn the_find_key_opens_its_bar(cx: &mut TestAppContext) {
    let (hears, cx) = shown(cx);
    hears.print("foo bar foo", cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-shift-f"
    });
    cx.run_until_parked();
    // The bar has the keys now, not the shell.
    cx.simulate_input("foo");
    assert_eq!(hears.typed(), "");
}

#[gpui_kit::test]
fn a_program_that_asked_for_the_mouse_is_told(cx: &mut TestAppContext) {
    let (hears, cx) = shown(cx);
    hears.print("\x1b[?1000h\x1b[?1006h", cx);
    cx.simulate_click(hears.over(2.5), Modifiers::default());
    assert_eq!(hears.typed(), "\x1b[<0;3;1M\x1b[<0;3;1m");
}
