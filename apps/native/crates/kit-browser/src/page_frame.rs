//! `browser/PageFrame`: where a web page beside the conversation is drawn (ADR-100), with `PageEmpty` (what shows where
//! no page has loaded) and `CommentBox` (a comment written on an element of the page).
//!
//! The page itself is the host's (`althar-web-view`'s native view, laid over the place this frame measures), so what
//! the frame draws of it is its area: a `.page` element of the area's box, or of a device's in a well, with the
//! picture of the page (`still`) in it where the host gives one, as the web's `<img>` is drawn. Where no picture is
//! given, the page area is the plain element of that size and background, with nothing in it.
//!
//! The web's `placeRef` (the host measures the place to lay its view over it) and `onStill` (the picture is drawn, the
//! view can step aside) are the host's to ask of this frame's window, not of its element: nothing of them is drawn.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    foundations::{Icon, IconName, picture::Picture},
    observe::Observe as _,
    primitives::{Button, ButtonSize, ButtonVariant},
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window,
    base::input::{InputEditorStyle, InputEvent, TextareaState},
    div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("browser/PageFrame/PageFrame.module.css");

/// A box in the frame's pixels: where the page sits in a well, or the element a comment is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// What a story's JSON gives the frame beside its slots.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageFrameProps {
    /// Where the page sits in the area, at a device's size; without it, the page fills the area.
    pub page: Option<PageBox>,
    /// A picture of the page in its place, while something of the window's is over it.
    pub still: Option<SharedString>,
}

/// Where a web page beside the conversation is drawn.
#[derive(IntoElement)]
pub struct PageFrame {
    props: PageFrameProps,
    empty: Option<AnyElement>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl PageFrame {
    pub fn new(props: PageFrameProps) -> PageFrame {
        PageFrame {
            props,
            empty: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// What shows where no page has loaded yet.
    pub fn empty(mut self, empty: impl IntoElement) -> PageFrame {
        self.empty = Some(empty.into_any_element());
        self
    }
}

impl ParentElement for PageFrame {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for PageFrame {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The document a `data:image/svg+xml` source holds, percent-decoded. Other sources give nothing.
fn document_of(src: &str) -> Option<SharedString> {
    let (head, body) = src.strip_prefix("data:")?.split_once(',')?;
    if !head.starts_with("image/svg+xml") || head.ends_with(";base64") {
        return None;
    }
    let raw = body.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        match raw[at] {
            b'%' if raw.len() >= at + 3 => {
                let hex = std::str::from_utf8(&raw[at + 1..at + 3]).ok()?;
                bytes.push(u8::from_str_radix(hex, 16).ok()?);
                at += 3;
            }
            byte => {
                bytes.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(bytes).ok().map(Into::into)
}

impl RenderOnce for PageFrame {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let PageFrameProps { page, still } = self.props;
        let mut frame = el(&STYLES, "frame").refine(&self.style);
        if page.is_some() {
            frame = frame.class(&STYLES, "well");
        }
        frame = frame.child(el(&STYLES, "place"));
        if let Some(empty) = self.empty {
            frame = frame.child(el(&STYLES, "empty").element(empty));
        }
        if still.is_some() || page.is_some() {
            let mut area = el(&STYLES, "page");
            match page {
                None => area = area.class(&STYLES, "fill"),
                Some(at) => {
                    area = area
                        .style("left", format!("{}px", at.x))
                        .style("top", format!("{}px", at.y))
                        .style("width", format!("{}px", at.width))
                        .style("height", format!("{}px", at.height));
                }
            }
            if let Some(svg) = still.as_deref().and_then(document_of) {
                area = area.child(
                    el(&STYLES, "still")
                        .tag("img")
                        .attr("alt", "")
                        .element(Picture::new(svg).image()),
                );
            } else if still.is_some() {
                area = area.child(el(&STYLES, "still").tag("img").attr("alt", ""));
            }
            frame = frame.child(area);
        }
        for child in self.children {
            frame = frame.element(child);
        }
        frame
    }
}

/// Where no page has loaded yet: what will be here, and how it gets here.
#[derive(IntoElement)]
pub struct PageEmpty {
    children: Vec<AnyElement>,
}

impl PageEmpty {
    pub fn new() -> PageEmpty {
        PageEmpty {
            children: Vec::new(),
        }
    }
}

impl Default for PageEmpty {
    fn default() -> PageEmpty {
        PageEmpty::new()
    }
}

impl ParentElement for PageEmpty {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for PageEmpty {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut words = El::new().tag("p");
        for child in self.children {
            words = words.element(child);
        }
        el(&STYLES, "emptyState")
            .child(
                el(&STYLES, "emptyIcon")
                    .tag("svg")
                    .styling(Icon::new(IconName::Globe).size(18.)),
            )
            .child(words)
    }
}

/// What a story's JSON gives a comment box, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentBoxProps {
    /// The element, where it is in the frame: outlined, with the box beside it.
    pub at: PageBox,
    /// The frame's size, to keep the box inside it.
    pub room: Room,
    /// The number the comment has, or will have, in the composer and on its pin.
    pub n: u32,
    /// The element at a glance, `span.needs`, and its size, `282 × 16`.
    pub element: SharedString,
    pub size: SharedString,
    #[serde(default)]
    pub default_value: String,
    /// A comment made before, written again: Save and Remove rather than Comment.
    #[serde(default)]
    pub existing: bool,
}

/// The frame's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub width: f32,
    pub height: f32,
}

const WIDTH: f32 = 300.;
const TALL: f32 = 132.;
const GAP: f32 = 8.;

/// Where the box goes: under the element where it fits, else over it, else inside the frame's foot; across, lined up
/// with it and kept in.
pub fn box_place(at: PageBox, room: Room) -> (f32, f32, f32) {
    let width = WIDTH.min(160_f32.max(room.width - GAP * 2.));
    let x = GAP.max(at.x.min(room.width - width - GAP));
    let below = at.y + at.height + GAP;
    let above = at.y - GAP - TALL;
    let y = if below + TALL <= room.height - GAP {
        below
    } else if above >= GAP {
        above
    } else {
        GAP.max(room.height - TALL - GAP)
    };
    (x, y, width)
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type ActWith = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// A comment written on an element of the page: Enter adds it, Shift-Enter starts a new line, Escape leaves it.
#[derive(IntoElement)]
pub struct CommentBox {
    id: ElementId,
    props: CommentBoxProps,
    on_submit: Option<ActWith>,
    on_cancel: Option<Act>,
    on_remove: Option<Act>,
}

impl CommentBox {
    pub fn new(id: impl Into<ElementId>, props: CommentBoxProps) -> CommentBox {
        CommentBox {
            id: id.into(),
            props,
            on_submit: None,
            on_cancel: None,
            on_remove: None,
        }
    }

    /// The note, trimmed, as it is added.
    pub fn on_submit(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> CommentBox {
        self.on_submit = Some(Rc::new(on));
        self
    }

    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CommentBox {
        self.on_cancel = Some(Rc::new(on));
        self
    }

    /// Remove, offered where a comment made before is written again.
    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CommentBox {
        self.on_remove = Some(Rc::new(on));
        self
    }
}

/// What the box keeps: its note, as the textarea holds it, and whether it has taken focus yet.
struct Kept {
    focused: bool,
    /// What Enter adds the note with, as this frame gives it.
    on_submit: Option<ActWith>,
    subscription: Option<gpui_kit::Subscription>,
}

impl RenderOnce for CommentBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = words().kit.browser.comment_box;
        let id = self.id;
        let CommentBoxProps {
            at,
            room,
            n,
            element,
            size,
            default_value,
            existing,
        } = self.props;
        let label = SharedString::from(text.label(&element));
        let (x, y, width) = box_place(at, room);

        let area = window.use_keyed_state((id.clone(), "area"), cx, |window, cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder(text.placeholder)
                .submit_on_enter(true)
                .default_value(default_value)
        });
        let theme = cx.theme().tokens;
        area.update(cx, |area, _| {
            area.set_editor_style(InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                diagnostics: althar_kit::spelling::marks(),
                ..InputEditorStyle::default()
            })
        });
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept {
            focused: false,
            on_submit: None,
            subscription: None,
        });
        let on_submit = self.on_submit.clone();
        kept.update(cx, |kept, _| kept.on_submit = on_submit);
        // Typing redraws the box: Comment is disabled while the note is blank. Enter adds it; Shift-Enter is a new line.
        if kept.read(cx).subscription.is_none() {
            let state = kept.clone();
            let subscription =
                window.subscribe(&area, cx, move |area, event, window, cx| match event {
                    InputEvent::Change => window.refresh(),
                    InputEvent::PressEnter { shift: false, .. } => {
                        let said = area.read(cx).value().trim().to_string();
                        let on = state.read(cx).on_submit.clone();
                        if let (false, Some(on)) = (said.is_empty(), on) {
                            on(said.into(), window, cx);
                        }
                    }
                    _ => {}
                });
            kept.update(cx, |kept, _| kept.subscription = Some(subscription));
        }
        // It takes focus as it opens, with the caret at the end of what it holds.
        if !kept.read(cx).focused {
            kept.update(cx, |kept, _| kept.focused = true);
            // Once it is drawn: focus given to a field not yet in the frame is dropped with that frame.
            let area = area.clone();
            window.defer(cx, move |window, cx| {
                area.update(cx, |area, cx| area.focus(window, cx));
            });
        }
        let focus = gpui_kit::Focusable::focus_handle(area.read(cx), cx);
        let focused = focus.is_focused(window);
        althar_kit::spelling::follow(&area, true, focused, window, cx);
        let note = area.read(cx).value();
        let blank = note.trim().is_empty();

        let submit = {
            let area = area.clone();
            let on_submit = self.on_submit.clone();
            move |window: &mut Window, cx: &mut App| {
                let said = area.read(cx).value().trim().to_string();
                if said.is_empty() {
                    return;
                }
                if let Some(on) = &on_submit {
                    on(said.into(), window, cx);
                }
            }
        };
        let cancel = {
            let on_cancel = self.on_cancel.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(on) = &on_cancel {
                    on(window, cx);
                }
            }
        };

        let outline = el(&STYLES, "outline")
            .attr("aria-hidden", "true")
            .style("left", format!("{}px", at.x))
            .style("top", format!("{}px", at.y))
            .style("width", format!("{}px", at.width))
            .style("height", format!("{}px", at.height))
            .child(
                el(&STYLES, "name")
                    .tag("span")
                    .text(element.clone())
                    .child(el(&STYLES, "size").tag("span").text(size)),
            );

        let mut actions = el(&STYLES, "actions").tag("span");
        if let (true, Some(remove)) = (existing, self.on_remove.clone()) {
            actions = actions.child(
                el(&STYLES, "remove")
                    .style("display", "inline-flex")
                    .styling(
                        Button::new((id.clone(), "remove"), text.remove)
                            .variant(ButtonVariant::Quiet)
                            .size(ButtonSize::Small)
                            .on_click(move |_, window, cx| remove(window, cx)),
                    ),
            );
        }
        actions = actions
            .element(
                Button::new((id.clone(), "cancel"), text.cancel)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .on_click({
                        let cancel = cancel.clone();
                        move |_, window, cx| cancel(window, cx)
                    }),
            )
            .element(
                Button::new(
                    (id.clone(), "add"),
                    if existing { text.save } else { text.add },
                )
                .variant(ButtonVariant::Signal)
                .size(ButtonSize::Small)
                .submit(true)
                .disabled(blank)
                .on_click({
                    let submit = submit.clone();
                    move |_, window, cx| submit(window, cx)
                }),
            );

        let field = el(&STYLES, "field")
            .tag("textarea")
            .attr("rows", "3")
            .attr("placeholder", text.placeholder)
            .attr("data-own-escape", "")
            .on(div()
                .id((id.clone(), "field"))
                .role(Role::MultilineTextInput)
                .aria_label(label.clone())
                .aria_placeholder(text.placeholder)
                .when(!blank, |field| field.aria_value(note.clone())))
            // The textarea's focus is the textbox's, as on the web: GPUI puts it on the input under this element,
            // which has no node of its own.
            .finish(move |host| {
                let given = focus.clone();
                althar_kit::observe::say(althar_kit::observe::Said {
                    focus: Some(focus),
                    attrs: vec![
                        ("rows".into(), "3".into()),
                        ("placeholder".into(), text.placeholder.into()),
                        ("data-own-escape".into(), "".into()),
                    ],
                    ..Default::default()
                });
                althar_kit::aria::AriaExt::aria(host, Default::default())
                    .focused_by(&given)
                    .observe()
                    .into_any_element()
            })
            .element(gpui_kit::base::input::Textarea::new(&area));

        let form = el(&STYLES, "box")
            .tag("form")
            .id((id.clone(), "box"))
            .on(div()
                .id((id.clone(), "form"))
                .role(Role::Form)
                .aria_label(label.clone())
                // Escape leaves.
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                        window.prevent_default();
                        cx.stop_propagation();
                        cancel(window, cx);
                    }
                }))
            .observed()
            .style("--x", format!("{x}px"))
            .style("--y", format!("{y}px"))
            .style("--w", format!("{width}px"))
            .child(
                el(&STYLES, "n")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text(n.to_string()),
            )
            .child(field)
            .child(actions);

        El::new()
            .style("display", "contents")
            .child(outline)
            .child(form)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use super::{CommentBox, CommentBoxProps, PageBox, Room, box_place};
    use crate::harness::{app, frame, keys, nodes, open};

    const BANNER: PageBox = PageBox {
        x: 24.,
        y: 124.,
        width: 592.,
        height: 56.,
    };
    const ROOM: Room = Room {
        width: 640.,
        height: 700.,
    };

    #[test]
    fn the_box_goes_under_the_element_where_it_fits_else_over_it_else_in_the_foot() {
        assert_eq!(box_place(BANNER, ROOM), (24., 188., 300.));
        let foot = PageBox {
            x: 24.,
            y: 584.,
            width: 592.,
            height: 52.,
        };
        assert_eq!(box_place(foot, ROOM), (24., 444., 300.));
        let tall = PageBox {
            y: 20.,
            height: 640.,
            ..BANNER
        };
        assert_eq!(box_place(tall, ROOM), (24., 560., 300.));
        // Across, lined up with the element and kept in.
        let right = PageBox { x: 600., ..BANNER };
        assert_eq!(box_place(right, ROOM).0, 332.);
    }

    fn comment_node(
        role: Role,
        name: &str,
        cx: &mut VisualTestContext,
    ) -> althar_kit::observe::Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a {role:?} named {name}"))
    }

    /// The story's play: the note has focus, Comment waits for words, and Enter adds what was said.
    #[test]
    fn takes_focus_waits_for_words_and_adds_on_enter() {
        let sent = Rc::new(RefCell::new(Vec::<String>::new()));
        let cancelled = Rc::new(RefCell::new(0));
        let mut app = app();
        let (log, off) = (sent.clone(), cancelled.clone());
        let cx = open(&mut app, move |_, _| {
            let (log, off) = (log.clone(), off.clone());
            CommentBox::new(
                "comment",
                CommentBoxProps {
                    at: BANNER,
                    room: ROOM,
                    n: 1,
                    element: "div.banner".into(),
                    size: "592 × 56".into(),
                    default_value: String::new(),
                    existing: false,
                },
            )
            .on_submit(move |note, _, _| log.borrow_mut().push(note.to_string()))
            .on_cancel(move |_, _| *off.borrow_mut() += 1)
            .into_any_element()
        });
        for _ in 0..3 {
            cx.run_until_parked();
            frame(cx);
        }
        let comment = |cx: &mut VisualTestContext| comment_node(Role::Button, "Comment", cx);
        assert!(comment(cx).node.is_disabled(), "Comment waits for words");
        cx.simulate_input("  Say what happened ");
        frame(cx);
        assert!(!comment(cx).node.is_disabled(), "and takes them");
        keys("enter", cx);
        assert_eq!(*sent.borrow(), vec!["Say what happened".to_string()]);
        keys("escape", cx);
        assert_eq!(*cancelled.borrow(), 1);
    }
}
