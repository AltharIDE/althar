//! `thread/Code/CodeRef`: a name in what an agent wrote that names code, as its host found it: pressed, the file
//! beside the thread, or closed again there; ⌘-pressed, in the person's editor. Without a host for code it is code
//! text, as before.
//!
//! A pointer resting on it opens a peek at its lines (what the host fills a [`super::CodePeek`] with), until it goes
//! or the name is pressed.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{InitialFocus, OpenWith, Opening, Placement, Popover, Pressable},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, IntoElement as _, ParentElement as _, Styled as _, Window, canvas,
    prelude::FluentBuilder as _,
};

use super::{FoundCode, code_key, lines_of, name_of, without_lines};
use crate::shell::CodeShell;

static STYLES: Module = Module::new("thread/Code/Code.module.css");
static CODE: Module = Module::new("primitives/Code/Code.module.css");

/// Where a name points, as its chip names it: the file and its lines, or the name of several.
pub fn where_of(found: &FoundCode) -> String {
    match found {
        FoundCode::Several { name, .. } => name.to_string(),
        FoundCode::File(file) => format!("{}{}", file.path, lines_of(file.line, file.end)),
        FoundCode::Missing { path, .. } => path.to_string(),
    }
}

/// Shuts the peek over a name, as pressing it does.
type Shut = Rc<dyn Fn(&mut Window, &mut App)>;

/// The chip for `found`, a name in what an agent wrote; `plain` where it was written into the words without
/// backticks, and stays words, underlined. Without a host for code, code text (or the words, plain).
pub fn code_ref(
    id: ElementId,
    found: &FoundCode,
    plain: bool,
    code: Option<&Rc<CodeShell>>,
    peek: Option<(Opening, Shut)>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (opening, shut_peek) = peek.unzip();
    let Some(code) = code else {
        return match plain {
            true => El::new().tag("span").text(found.name().clone()),
            false => el(&CODE, "code").tag("code").text(found.name().clone()),
        };
    };
    let key = code_key(found);
    let open = code.opened.as_ref() == Some(&key);
    let place = where_of(found);
    let name = words().kit.thread.code_ref.open(&place);
    let on_press = {
        let (code, found) = (code.clone(), found.clone());
        let pressed = id.clone();
        Rc::new(
            move |event: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                // A press opens the file; it doesn't toggle the peek, which is the pointer's.
                if let Some(shut) = &shut_peek {
                    shut(window, cx);
                }
                let modified = event.modifiers().platform || event.modifiers().control;
                match (&found, &code.open_in_editor, &code.close) {
                    (FoundCode::File(file), Some(editor), _) if modified => {
                        let _ = file;
                        editor(&found, window, cx)
                    }
                    (_, _, Some(close)) if open => close(window, cx),
                    _ => (code.open)(&found, Some(&pressed), window, cx),
                }
                window.refresh();
            },
        )
    };
    let popup = opening.as_ref().and_then(|opening| opening.popup);
    let sought = code.sought.clone().filter(|sought| {
        sought.key == key && id.to_string().contains(&*sought.said_in) && sought.at.get().is_none()
    });
    let peeked = opening.as_ref().and_then(|opening| opening.expanded) == Some(true);
    let (host, pointer) = Pressable {
        on_click: Some(on_press),
        expanded: opening.as_ref().and_then(|opening| opening.expanded),
        focus: opening.map(|opening| opening.focus),
        ..Pressable::new(
            id.clone(),
            name.into(),
            forced::take(Kind::new("button").attr("data-code-ref", "")),
        )
    }
    .build(window, cx);
    let mut chip = match plain {
        true => el(&STYLES, "plain"),
        false => {
            let mut chip = el(&STYLES, "ref");
            if matches!(found, FoundCode::Missing { .. }) {
                chip = chip.class(&STYLES, "missing");
            }
            if found.file().is_some_and(|file| file.symbol.is_some()) {
                chip = chip.class(&STYLES, "symbol");
            }
            chip
        }
    }
    .tag("button")
    .attr("data-code-ref", key.to_string());
    if open {
        chip = chip.attr("data-open", "true");
    }
    // Its peek open, it is drawn as pointed at, wherever in the peek the pointer has gone.
    if peeked {
        chip = chip.attr("data-state", "open");
    }
    chip = chip.id(id).pointer(pointer).on(host).finish(move |host| {
        host.aria(Aria {
            has_popup: popup,
            ..Aria::default()
        })
        .when_some(sought, |host, sought| {
            let measure = canvas(
                move |bounds, _, _| {
                    // The first of those naming it in the item.
                    if sought.at.get().is_none() {
                        sought.at.set(Some(bounds));
                    }
                },
                |_, (), _, _| {},
            );
            host.child(measure.absolute().inset_0())
        })
        .observe()
        .into_any_element()
    });
    if plain {
        return chip.text(found.name().clone());
    }
    // What the name says on its chip: the file's name and lines, the name in code as written, or the name of one that
    // isn't there.
    if let Some(symbol) = found
        .file()
        .and_then(|file| file.symbol.as_ref())
        .map(|_| found.name().clone())
    {
        return chip.child(El::new().tag("span").text(symbol));
    }
    let (label, lines) = match found {
        FoundCode::Several {
            name, line, end, ..
        } => (
            name_of(without_lines(name)).to_owned(),
            lines_of(*line, *end),
        ),
        FoundCode::File(file) => (
            name_of(&file.path).to_owned(),
            lines_of(file.line, file.end),
        ),
        FoundCode::Missing { path, .. } => (name_of(path).to_owned(), String::new()),
    };
    let mut words = El::new().tag("span").text(label);
    if !lines.is_empty() {
        words = words.child(el(&STYLES, "refLines").tag("span").text(lines));
    }
    chip.child(
        El::new()
            .tag("svg")
            .styling(Icon::new(IconName::File).size(11.)),
    )
    .child(words)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, time::Duration};

    use gpui_kit::{Modifiers, accesskit::Role, div, point, px};

    use super::*;
    use crate::harness::{Count, after, app, click, frame, inside, nodes, open};

    #[test]
    fn names_where_a_name_points() {
        let found: FoundCode = serde_json::from_str(
            r#"{ "kind": "missing", "name": "src/refund/limit.ts", "path": "src/refund/limit.ts", "near": [] }"#,
        )
        .unwrap();
        assert_eq!(where_of(&found), "src/refund/limit.ts");
    }

    /// Pointed at, a name opens a peek at its lines after a moment; pressed, the file opens and the peek shuts, and the
    /// press opens none; and while the file is open beside, pointing at its name shows nothing.
    #[test]
    fn a_pointer_opens_the_peek_and_a_press_opens_the_file() {
        let mut app = app();
        let opened = Rc::new(RefCell::new(None::<gpui_kit::SharedString>));
        let presses = Count::default();
        let cx = open(&mut app, {
            let (opened, presses) = (opened.clone(), presses.clone());
            move |_, _| {
                let found: FoundCode = serde_json::from_str(FILE).unwrap();
                let presses = presses.clone();
                let code = CodeShell {
                    found: Rc::new(|_, _, _| None),
                    peek: Rc::new(|_, _, _, _| {
                        div()
                            .w(px(200.))
                            .h(px(80.))
                            .child("its lines")
                            .into_any_element()
                    }),
                    open: Rc::new(move |_, _, _, _| presses.bump()),
                    open_by_name: None,
                    open_in_editor: None,
                    opened: opened.borrow().clone(),
                    sought: None,
                    close: None,
                };
                CodeRef {
                    id: "ref".into(),
                    found,
                    plain: false,
                    code: Some(Rc::new(code)),
                }
                .into_any_element()
            }
        });
        let peeks = |cx: &mut gpui_kit::VisualTestContext| {
            nodes(cx)
                .iter()
                .any(|node| node.node.role() == Role::Dialog)
        };
        let (on, off) = (inside(10., 8.), point(px(700.), px(500.)));
        let hover = |at, cx: &mut gpui_kit::VisualTestContext| {
            cx.simulate_mouse_move(at, None, Modifiers::none());
            frame(cx);
        };
        hover(on, cx);
        assert!(!peeks(cx), "it waits a moment");
        after(Duration::from_millis(200), cx);
        assert!(peeks(cx), "pointed at, it opens");
        click(on, cx);
        after(Duration::from_millis(400), cx);
        assert_eq!(presses.get(), 1);
        assert!(!peeks(cx), "pressed, it shuts");
        // Open beside, its name shows no peek.
        *opened.borrow_mut() = Some(code_key(&serde_json::from_str(FILE).unwrap()));
        hover(off, cx);
        after(Duration::from_millis(400), cx);
        hover(on, cx);
        after(Duration::from_millis(400), cx);
        assert!(!peeks(cx), "open beside, it shows none");
        // Left while it was open beside, it shows none once another is open there.
        hover(off, cx);
        after(Duration::from_millis(400), cx);
        *opened.borrow_mut() = None;
        cx.update(|window, _| window.refresh());
        after(Duration::from_millis(400), cx);
        assert!(!peeks(cx), "left, it isn't wanted any more");
    }

    /// A name wider than the message it stands in is no wider than its line, cut with "…".
    #[test]
    fn a_name_wider_than_its_line_is_cut() {
        use althar_kit::{css::El, observe};
        {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let name = "RefundsForPartnersWhoNeverPickUpThePhone".repeat(4);
                let found: FoundCode = serde_json::from_value(serde_json::json!({
                    "kind": "missing", "name": format!("src/{name}.ts"), "path": format!("src/{name}.ts"), "near": [],
                }))
                .unwrap();
                let code = CodeShell {
                    found: Rc::new(|_, _, _| None),
                    peek: Rc::new(|_, _, _, _| div().into_any_element()),
                    open: Rc::new(|_, _, _, _| {}),
                    open_by_name: None,
                    open_in_editor: None,
                    opened: None,
                    sought: None,
                    close: None,
                };
                let chip = CodeRef {
                    id: "ref".into(),
                    found: found.clone(),
                    plain: false,
                    code: Some(Rc::new(code)),
                };
                El::new()
                    .style("width", "300px")
                    .child(
                        El::new()
                            .tag("p")
                            .style("margin", "0")
                            .text("In ")
                            .inline(chip)
                            .text(" ")
                            .text(name.clone())
                            .text(", once."),
                    )
                    .child(El::new().tag("p").style("margin", "0").text("After."))
                    .into_any_element()
            });
            cx.update(|window, _| window.keep_painted_text(true));
            frame(cx);
            let chip = nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == Role::Button)
                .expect("the chip");
            assert!(chip.bounds.size.width <= px(300.), "{:?}", chip.bounds);
            let texts = cx.update(|window, _| observe::painted_text(window));
            assert!(texts.iter().any(|line| line.text.ends_with('…')), "cut");
            // What follows starts under the last line drawn: the chip was as narrow when the height was taken.
            let top = |said: &str| {
                (texts.iter().find(|line| line.text.ends_with(said)))
                    .unwrap_or_else(|| panic!("{said} in {texts:?}"))
                    .bounds
                    .origin
                    .y
            };
            let line = top("After.") - top(", once.");
            assert!(line < px(30.), "{line:?} {texts:?}");
        }
    }

    /// Pressed open and shut again before the pointer has rested there: the peek the pointer asked for still comes, as
    /// neither press is the peek's.
    #[test]
    fn two_quick_presses_leave_the_peek_to_the_pointer() {
        let mut app = app();
        let opened = Rc::new(RefCell::new(None::<gpui_kit::SharedString>));
        let cx = open(&mut app, {
            let opened = opened.clone();
            move |_, _| {
                let (opens, closes) = (opened.clone(), opened.clone());
                let code = CodeShell {
                    found: Rc::new(|_, _, _| None),
                    peek: Rc::new(|_, _, _, _| div().child("its lines").into_any_element()),
                    open: Rc::new(move |found, _, _, _| {
                        *opens.borrow_mut() = Some(code_key(found));
                    }),
                    open_by_name: None,
                    open_in_editor: None,
                    opened: opened.borrow().clone(),
                    sought: None,
                    close: Some(Rc::new(move |_, _| *closes.borrow_mut() = None)),
                };
                CodeRef {
                    id: "ref".into(),
                    found: serde_json::from_str(FILE).unwrap(),
                    plain: false,
                    code: Some(Rc::new(code)),
                }
                .into_any_element()
            }
        });
        let on = inside(10., 8.);
        cx.simulate_mouse_move(on, None, Modifiers::none());
        frame(cx);
        click(on, cx);
        assert!(opened.borrow().is_some());
        click(on, cx);
        assert!(opened.borrow().is_none());
        after(Duration::from_millis(300), cx);
        let peeks = (nodes(cx).iter()).any(|node| node.node.role() == Role::Dialog);
        assert!(peeks);
    }

    const FILE: &str = r#"{ "kind": "file", "name": "src/a.ts:22-33", "path": "src/a.ts", "byName": false,
        "bytes": 1, "lines": 40, "content": "text", "changed": null, "since": null, "line": 22, "end": 33 }"#;

    #[test]
    fn names_a_file_with_its_lines_and_several_by_their_name() {
        let found: FoundCode = serde_json::from_str(
            r#"{ "kind": "file", "name": "src/a.ts:22-33", "path": "src/a.ts", "byName": false,
                 "bytes": 1, "lines": 40, "content": "text", "changed": null, "since": null,
                 "line": 22, "end": 33 }"#,
        )
        .unwrap();
        assert_eq!(where_of(&found), "src/a.ts:22–33");
        let several: FoundCode = serde_json::from_str(
            r#"{ "kind": "several", "name": "model.ts", "paths": ["a/model.ts", "b/model.ts"] }"#,
        )
        .unwrap();
        assert_eq!(where_of(&several), "model.ts");
    }
}

/// [`code_ref`] as a part of its own, for a line of words that is drawn without the window at hand.
#[derive(gpui_kit::IntoElement)]
pub struct CodeRef {
    pub id: ElementId,
    pub found: FoundCode,
    pub plain: bool,
    pub code: Option<Rc<CodeShell>>,
}

impl gpui_kit::RenderOnce for CodeRef {
    fn render(self, window: &mut Window, cx: &mut App) -> impl gpui_kit::IntoElement {
        let CodeRef {
            id,
            found,
            plain,
            code,
        } = self;
        let Some(shell) = code.clone() else {
            return code_ref(id, &found, plain, None, None, window, cx).into_any_element();
        };
        // Pointed at, a peek at its lines; not while it is open beside, where the panel shows it already.
        let peek = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), "peek".into()),
            cx,
            |_, _| false,
        );
        let open = shell.opened.as_ref() == Some(&code_key(&found));
        // A press can open it before the pointer has rested long enough for its peek: that isn't wanted any more.
        if open && *peek.read(cx) {
            peek.update(cx, |peek, _| *peek = false);
        }
        let peeking = *peek.read(cx) && !open;
        let place = where_of(&found);
        let chip = {
            let (id, found, code) = (id.clone(), found.clone(), code.clone());
            let shut: Shut = {
                let peek = peek.clone();
                Rc::new(move |_, cx| peek.update(cx, |peek, _| *peek = false))
            };
            OpenWith(Box::new(move |opening| {
                (
                    gpui_kit::IntoElement::into_any_element(ChipOf {
                        id,
                        found,
                        plain,
                        code,
                        opening: std::cell::Cell::new(Some(opening)),
                        shut,
                    }),
                    true,
                )
            }))
        };
        let mut popover = Popover::new(
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), "popover".into()),
            chip,
            place,
        )
        .hover(true)
        .anchor_only(true)
        .open(peeking)
        .on_open_change(move |now, window, cx| {
            peek.update(cx, |peek, _| *peek = now);
            window.refresh();
        })
        .padded(false)
        .initial_focus(InitialFocus::Panel)
        .placement(Placement::Below)
        .width(620.);
        if peeking {
            popover = popover.child((shell.peek)(&found, Some(&id), window, cx));
        }
        popover.into_any_element()
    }
}

/// The chip, made as its popover draws it, told what the popover says of it.
#[derive(gpui_kit::IntoElement)]
struct ChipOf {
    id: ElementId,
    found: FoundCode,
    plain: bool,
    code: Option<Rc<CodeShell>>,
    opening: std::cell::Cell<Option<Opening>>,
    shut: Shut,
}

impl gpui_kit::RenderOnce for ChipOf {
    fn render(self, window: &mut Window, cx: &mut App) -> impl gpui_kit::IntoElement {
        code_ref(
            self.id,
            &self.found,
            self.plain,
            self.code.as_ref(),
            self.opening.take().map(|opening| (opening, self.shut)),
            window,
            cx,
        )
    }
}
