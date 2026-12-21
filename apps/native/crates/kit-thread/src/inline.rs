//! `thread/Inline`: what sits in a line of running text: a file named by `FileRef`, and a numbered citation, `Cite`.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{
        Align, HoverCard, OpenWith, Opening, Placement, Pressable, Tooltip, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/Inline/Inline.module.css");

type OnOpen = Rc<dyn Fn(&mut Window, &mut App)>;

/// A file in running text: its name, with the whole path on hover. Opens it in the editor when it can. Sits on the
/// text's baseline.
#[derive(IntoElement)]
pub struct FileRef {
    id: ElementId,
    path: SharedString,
    line: Option<f64>,
    on_open: Option<OnOpen>,
}

impl FileRef {
    pub fn new(id: impl Into<ElementId>, path: impl Into<SharedString>) -> FileRef {
        FileRef {
            id: id.into(),
            path: path.into(),
            line: None,
            on_open: None,
        }
    }

    pub fn line(mut self, line: f64) -> FileRef {
        self.line = Some(line);
        self
    }

    /// Open it in the editor. Without it, the reference is text.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> FileRef {
        self.on_open = Some(Rc::new(on));
        self
    }
}

/// A whole number as JS writes it into a string.
fn whole(n: f64) -> String {
    if n.fract() == 0. {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

impl RenderOnce for FileRef {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for FileRef {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.file_ref;
        let name = self
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&self.path)
            .to_owned();
        let at = self.line.map(whole);
        let place: SharedString = match &at {
            Some(line) => format!("{}:{line}", self.path).into(),
            None => self.path.clone(),
        };
        let body = move |root: El| {
            root.child(
                el(&STYLES, "icon")
                    .tag("svg")
                    .styling(Icon::new(IconName::File).size(11.)),
            )
            .child({
                let words = el(&STYLES, "name").tag("span").text(name);
                match at {
                    Some(line) => {
                        words.child(el(&STYLES, "line").tag("span").text(format!(":{line}")))
                    }
                    None => words,
                }
            })
        };
        let Some(on_open) = self.on_open else {
            let name_len = self.path.rsplit('/').next().map_or(0, str::len);
            let before = self.path[..self.path.len() - name_len].to_owned();
            return body(
                el(&STYLES, "ref still")
                    .tag("span")
                    .element(VisuallyHidden::new(before)),
            );
        };
        let id = self.id.clone();
        let label: SharedString = t.open(&place).into();
        let tip = place.clone();
        // The tooltip is drawn round the button, which takes what it says of itself.
        let opener = OpenWith(Box::new(move |opening: Opening| {
            let forced = forced::take(Kind::new("button").attr("aria-label", &label));
            let mut pressable = Pressable::new(id.clone(), label, forced);
            pressable.focus = Some(opening.focus);
            pressable.expanded = opening.expanded;
            pressable.description = opening.description;
            pressable.on_click = Some(Rc::new(move |_, window, cx| on_open(window, cx)));
            (
                Trigger {
                    pressable,
                    root: body(el(&STYLES, "ref").tag("button").id(id)),
                }
                .into_any_element(),
                true,
            )
        }));
        El::new()
            .style("display", "contents")
            .element(Tooltip::new((self.id, "tip"), opener, tip).align(Align::Start))
    }
}

/// The button a tooltip or card opens from.
#[derive(IntoElement)]
struct Trigger {
    pressable: Pressable,
    root: El,
}

impl RenderOnce for Trigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = self.pressable.build(window, cx);
        self.root.pointer(pointer).on(root).observed()
    }
}

/// A numbered citation. Where the claim comes from shows on hover or focus.
#[derive(IntoElement)]
pub struct Cite {
    id: ElementId,
    n: f64,
    card: gpui_kit::AnyElement,
    says: SharedString,
}

impl Cite {
    /// Citation `n`, whose `card` says where the claim comes from, and `says` that card's words.
    pub fn new(
        id: impl Into<ElementId>,
        n: f64,
        card: impl IntoElement,
        says: impl Into<SharedString>,
    ) -> Cite {
        Cite {
            id: id.into(),
            n,
            card: card.into_any_element(),
            says: says.into(),
        }
    }
}

impl RenderOnce for Cite {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Cite {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let label: SharedString = words().kit.thread.cite.source(self.n).into();
        let n = whole(self.n);
        let id = self.id.clone();
        let opener = OpenWith(Box::new(move |opening: Opening| {
            let forced = forced::take(Kind::new("button").attr("aria-label", &label));
            let mut pressable = Pressable::new(id.clone(), label, forced);
            pressable.focus = Some(opening.focus);
            pressable.expanded = opening.expanded;
            pressable.description = opening.description;
            (
                Trigger {
                    pressable,
                    root: el(&STYLES, "cite")
                        .tag("button")
                        .style("vertical-align", "baseline")
                        .id(id)
                        .text(n),
                }
                .into_any_element(),
                true,
            )
        }));
        // The card is drawn round the button, an inline box of its own: it sits where the button does (`vertical-align: 4px`).
        El::new()
            .style("display", "inline-block")
            .style("vertical-align", "4px")
            .element(
                HoverCard::new((self.id, "card"), opener, self.card, self.says)
                    .width(260.)
                    .placement(Placement::Above),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::whole;

    #[test]
    fn a_line_number_is_written_whole() {
        assert_eq!(whole(42.), "42");
    }
}
