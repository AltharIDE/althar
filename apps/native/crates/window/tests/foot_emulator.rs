//! The terminal a shell draws in (`features/foot/emulator.rs`), held to what xterm.js does for the renderer's
//! (`packages/ui/src/chrome/TerminalView/session.ts`): what it shows of what it is sent, what a key, a paste and the
//! mouse send, what is chosen, found and linked in it.

use alacritty_terminal::vte::ansi::CursorShape;
use althar_window::features::foot::emulator::{
    Emulator, Finding, Ink, Mark, Mods, Mouse, Size, readable,
};

fn of(cols: usize, rows: usize, printed: &str) -> Emulator {
    let mut terminal = Emulator::new(Size { cols, rows });
    let _ = terminal.write(printed);
    terminal
}

const NONE: Mods = Mods {
    shift: false,
    alt: false,
    ctrl: false,
};
const SHIFT: Mods = Mods {
    shift: true,
    ..NONE
};
const ALT: Mods = Mods { alt: true, ..NONE };
const CTRL: Mods = Mods { ctrl: true, ..NONE };

#[test]
fn shows_what_a_shell_prints_in_runs_drawn_alike() {
    let terminal = of(
        20,
        3,
        "plain \x1b[1;31mred\x1b[0m x\r\n\x1b[7minverse\x1b[0m",
    );
    assert_eq!(terminal.text(), "plain red x\ninverse");
    let rows = terminal.rows();
    let first: Vec<_> = rows[0]
        .iter()
        .map(|run| (run.col, run.text.as_str(), run.ink, run.bold))
        .collect();
    assert_eq!(
        first,
        [
            (0, "plain", Ink::Text, false),
            (6, "red", Ink::Ansi(1), true),
            (10, "x", Ink::Text, false),
        ]
    );
    let inverse = &rows[1][0];
    assert_eq!((inverse.ink, inverse.paper), (Ink::Paper, Ink::Text));
    assert!(rows[2].is_empty());
}

#[test]
fn mixes_the_256_colours_and_the_true_ones() {
    let terminal = of(
        20,
        1,
        "\x1b[38;5;9ma\x1b[38;5;208mb\x1b[38;5;244mc\x1b[38;2;1;2;3md",
    );
    let inks: Vec<_> = terminal.rows()[0].iter().map(|run| run.ink).collect();
    assert_eq!(
        inks,
        [
            Ink::Ansi(9),
            Ink::Mixed(255, 135, 0),
            Ink::Mixed(128, 128, 128),
            Ink::Mixed(1, 2, 3),
        ]
    );
}

#[test]
fn gives_a_wide_character_two_cells_and_a_run_of_its_own() {
    let terminal = of(20, 1, "a漢b");
    let runs: Vec<_> = terminal.rows()[0]
        .iter()
        .map(|run| (run.col, run.cells, run.text.clone()))
        .collect();
    assert_eq!(
        runs,
        [(0, 1, "a".into()), (1, 2, "漢".into()), (3, 1, "b".into())]
    );
    assert_eq!(terminal.text(), "a漢b");
}

#[test]
fn has_a_blinking_bar_where_it_types_until_the_shell_hides_it() {
    let mut terminal = of(20, 2, "$ ");
    let cursor = terminal.cursor().unwrap();
    assert_eq!((cursor.col, cursor.row), (2, 0));
    assert_eq!((cursor.shape, cursor.blinks), (CursorShape::Beam, true));
    let _ = terminal.write("\x1b[?25l");
    assert_eq!(terminal.cursor(), None);
}

#[test]
fn answers_its_shell_where_the_cursor_is_and_never_with_the_clipboard() {
    let mut terminal = of(20, 2, "$ ");
    assert_eq!(terminal.write("\x1b[6n"), "\x1b[1;3R");
    assert_eq!(terminal.write("\x1b]52;c;?\x07"), "");
}

#[test]
fn sends_each_key_as_xterm_does() {
    let mut terminal = of(20, 2, "");
    let sent = |terminal: &Emulator, key: &str, mods: Mods| terminal.key(key, mods, false);
    for (key, mods, bytes) in [
        ("enter", NONE, "\r"),
        ("backspace", NONE, "\x7f"),
        ("backspace", ALT, "\x1b\x7f"),
        ("tab", NONE, "\t"),
        ("tab", SHIFT, "\x1b[Z"),
        ("escape", NONE, "\x1b"),
        ("up", NONE, "\x1b[A"),
        ("left", CTRL, "\x1b[1;5D"),
        ("home", NONE, "\x1b[H"),
        ("delete", NONE, "\x1b[3~"),
        ("pageup", CTRL, "\x1b[5;5~"),
        ("f1", NONE, "\x1bOP"),
        ("f5", SHIFT, "\x1b[15;2~"),
        ("c", CTRL, "\x03"),
        ("[", CTRL, "\x1b"),
        ("space", CTRL, "\0"),
        ("b", ALT, "\x1bb"),
    ] {
        assert_eq!(
            sent(&terminal, key, mods).as_deref(),
            Some(bytes),
            "{key} {mods:?}"
        );
    }
    // What types itself is the text's, and Alt's characters on a Mac.
    assert_eq!(sent(&terminal, "a", NONE), None);
    assert_eq!(terminal.key("b", ALT, true), None);
    // A program that asked for its own arrows.
    let _ = terminal.write("\x1b[?1h");
    assert_eq!(sent(&terminal, "up", NONE).as_deref(), Some("\x1bOA"));
}

#[test]
fn pastes_lines_as_enter_ends_them_and_marked_where_the_shell_asks() {
    let mut terminal = of(20, 2, "");
    assert_eq!(terminal.pasted("a\r\nb\nc"), "a\rb\rc");
    let _ = terminal.write("\x1b[?2004h");
    // Nothing pasted can end the paste early.
    assert_eq!(terminal.pasted("a\x1b[201~b"), "\x1b[200~a[201~b\x1b[201~");
}

#[test]
fn chooses_characters_a_word_a_line_and_all_of_it() {
    let mut terminal = of(20, 3, "one two\r\nthree");
    terminal.choose(1, 0, false, 1);
    terminal.choose_to(5, 0, false);
    assert_eq!(terminal.chosen(), "ne t");
    assert_eq!(terminal.rows()[0][1].mark, Mark::Chosen);
    terminal.choose(5, 0, false, 2);
    assert_eq!(terminal.chosen(), "two");
    terminal.choose(5, 0, false, 3);
    assert_eq!(terminal.chosen(), "one two\n");
    terminal.choose_all();
    assert_eq!(terminal.chosen().trim_end(), "one two\nthree");
    terminal.choose_none();
    assert_eq!(terminal.chosen(), "");
}

#[test]
fn finds_every_match_and_goes_round_them() {
    let find = Finding::default();
    let mut terminal = of(20, 4, "error one\r\nError two\r\nterror");
    assert!(terminal.find("error", find));
    assert_eq!(terminal.found(), (Some(0), 3));
    assert!(terminal.find_again(find, false));
    assert_eq!(terminal.found(), (Some(1), 3));
    assert_eq!(terminal.chosen(), "Error");
    assert!(terminal.find_again(find, true) && terminal.find_again(find, true));
    assert_eq!(terminal.found(), (Some(2), 3));
    let marks: Vec<_> = terminal.rows()[..3]
        .iter()
        .flatten()
        .map(|run| run.mark)
        .filter(|mark| *mark != Mark::None)
        .collect();
    assert_eq!(marks, [Mark::Found, Mark::Found, Mark::At]);
    let case = Finding {
        case_sensitive: true,
        ..find
    };
    terminal.find("error", case);
    assert_eq!(terminal.found().1, 2);
    let word = Finding {
        whole_word: true,
        ..find
    };
    terminal.find("error", word);
    assert_eq!(terminal.found().1, 2);
    let regex = Finding {
        regex: true,
        ..find
    };
    terminal.find("t.r+or|one", regex);
    assert_eq!(terminal.found().1, 2);
    // Half a pattern finds nothing, and breaks nothing.
    assert!(!terminal.find("(", regex));
    assert!(!terminal.find("absent", find));
    terminal.find("error", find);
    terminal.end_find();
    assert_eq!(terminal.found(), (None, 0));
    assert_eq!(terminal.chosen(), "");
}

#[test]
fn finds_above_the_screen_and_scrolls_there() {
    let lines: String = (0..50).map(|line| format!("line {line}\r\n")).collect();
    let mut terminal = of(20, 5, &lines);
    assert_eq!(terminal.scrolled().0, 0);
    assert!(terminal.find("line 7", Finding::default()));
    assert!(terminal.scrolled().0 > 0);
    assert!(terminal.text().contains("line 7"));
    terminal.scroll_to_end();
    assert_eq!(terminal.scrolled().0, 0);
}

#[test]
fn a_mac_s_clear_leaves_the_line_the_cursor_is_on() {
    let mut terminal = of(20, 4, "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n$ now");
    terminal.clear();
    assert_eq!(terminal.text(), "$ now");
    assert_eq!(terminal.scrolled(), (0, 0));
    let cursor = terminal.cursor().unwrap();
    assert_eq!((cursor.col, cursor.row), (5, 0));
}

#[test]
fn knows_the_address_under_the_pointer_over_the_lines_it_wraps_on() {
    let terminal = of(20, 4, "at http://localhost:5173/app/long, now");
    let link = Some("http://localhost:5173/app/long".to_owned());
    assert_eq!(terminal.link_at(5, 0), link);
    assert_eq!(terminal.link_at(3, 1), link);
    assert_eq!(terminal.link_at(0, 0), None);
    // The comma after it isn't the address's.
    assert_eq!(terminal.link_at(13, 1), None);
    let named = of(20, 1, "\x1b]8;;https://althar.ai\x07here\x1b]8;;\x07 x");
    assert_eq!(named.link_at(1, 0).as_deref(), Some("https://althar.ai"));
    assert_eq!(named.link_at(5, 0), None);
}

#[test]
fn tells_a_program_of_the_mouse_only_where_it_asked() {
    let mut terminal = of(20, 4, "");
    assert_eq!(terminal.mouse(Mouse::Press(0), 2, 1, NONE), None);
    let _ = terminal.write("\x1b[?1002h\x1b[?1006h");
    let sent = |mouse, mods| terminal.mouse(mouse, 2, 1, mods);
    assert_eq!(sent(Mouse::Press(0), NONE).as_deref(), Some("\x1b[<0;3;2M"));
    assert_eq!(
        sent(Mouse::Release(0), NONE).as_deref(),
        Some("\x1b[<0;3;2m")
    );
    assert_eq!(
        sent(Mouse::Move(Some(0)), NONE).as_deref(),
        Some("\x1b[<32;3;2M")
    );
    assert_eq!(sent(Mouse::Move(None), NONE), None);
    assert_eq!(sent(Mouse::WheelUp, CTRL).as_deref(), Some("\x1b[<80;3;2M"));
    // On a screen of its own without the mouse, the wheel is the arrows'.
    let pager = of(20, 4, "\x1b[?1049h");
    assert_eq!(
        pager.mouse(Mouse::WheelDown, 0, 0, NONE).as_deref(),
        Some("\x1b[B")
    );
}

#[test]
fn moves_an_ink_that_doesn_t_read_until_it_does() {
    let paper = (255, 255, 255);
    // One that reads is as it is.
    assert_eq!(readable((20, 20, 23), paper, 4.5), (20, 20, 23));
    let yellow = readable((255, 255, 0), paper, 4.5);
    assert!(yellow.0 < 160 && yellow.1 < 160 && yellow.2 == 0);
    let on_night = readable((40, 40, 40), (30, 28, 25), 4.5);
    assert!(on_night.0 > 110);
}
