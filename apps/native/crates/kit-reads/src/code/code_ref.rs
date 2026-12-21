//! `thread/Code/CodeRef`: a name in what an agent wrote that names code, as its host found it: pressed, the file
//! beside the thread, or closed again there; ⌘-pressed, in the person's editor. Without a host for code it is code
//! text, as before.
//!
//! The peek a pointer over it opens on the web (a hover popover of [`super::CodePeek`]) isn't drawn yet.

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
use gpui_kit::{App, ElementId, IntoElement as _, ParentElement as _, Window};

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

/// The chip for `found`, a name in what an agent wrote; `plain` where it was written into the words without
/// backticks, and stays words, underlined. Without a host for code, code text (or the words, plain).
pub fn code_ref(
    id: ElementId,
    found: &FoundCode,
    plain: bool,
    code: Option<&Rc<CodeShell>>,
    opening: Option<Opening>,
    window: &mut Window,
    cx: &mut App,
) -> El {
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
    chip = chip.id(id).pointer(pointer).on(host).finish(move |host| {
        host.aria(Aria {
            has_popup: popup,
            ..Aria::default()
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
    use super::*;

    #[test]
    fn names_where_a_name_points() {
        let found: FoundCode = serde_json::from_str(
            r#"{ "kind": "missing", "name": "src/refund/limit.ts", "path": "src/refund/limit.ts", "near": [] }"#,
        )
        .unwrap();
        assert_eq!(where_of(&found), "src/refund/limit.ts");
    }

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
        let peeking = *peek.read(cx) && !open;
        let place = where_of(&found);
        let chip = {
            let (id, found, code) = (id.clone(), found.clone(), code.clone());
            OpenWith(Box::new(move |opening| {
                (
                    gpui_kit::IntoElement::into_any_element(ChipOf {
                        id,
                        found,
                        plain,
                        code,
                        opening: std::cell::Cell::new(Some(opening)),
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
}

impl gpui_kit::RenderOnce for ChipOf {
    fn render(self, window: &mut Window, cx: &mut App) -> impl gpui_kit::IntoElement {
        code_ref(
            self.id,
            &self.found,
            self.plain,
            self.code.as_ref(),
            self.opening.take(),
            window,
            cx,
        )
    }
}
