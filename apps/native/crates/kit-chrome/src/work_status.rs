//! `chrome/WorkStatus`: the project's work in two words, at the right of the bar: how many tasks are running, and how
//! many calls wait on you. The second is a way in: it opens the first of them. Pointed at, or with ArrowDown, it
//! shows what they are, each a way into its own; the one already on screen shows, but isn't a way anywhere. With
//! none, it says so and does nothing.
//!
//! Bare, the count is the words of a chip it sits in, such as a project's header's: no pill or dot of its own.
//!
//! Drawn from `WorkStatus.module.css` and, for the count's button, `ActionButton.module.css` (the kit's
//! `ActionButton` takes words alone, and the count holds a dot). The preview is the kit's hover [`Popover`], whose
//! delays are its own (160ms to open, 240ms to shut; the web's are 180 and 160), and which toggles with a press of
//! the count where the web's stays.

use std::{cell::Cell, rc::Rc, time::Duration};

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    control::focus_handle,
    css::{El, Module, el},
    forced::{self, Kind},
    observe::Observe as _,
    primitives::{
        Align, ClickHandler, InitialFocus, LiveDot, Opener, Opening, Placement, Popover, Pressable,
    },
};
use althar_words::{types::WorkStatusText, words};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, div, px,
};
use serde::Deserialize;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

static STYLES: Module = Module::new("chrome/WorkStatus/WorkStatus.module.css");
static ACTION: Module = Module::new("primitives/ActionButton/ActionButton.module.css");

/// Which end of the count the preview lines up with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewAlign {
    Start,
    #[default]
    End,
}

/// One thing that waits on you, as the preview lists it.
#[derive(Clone, Default)]
pub struct WorkNeed {
    pub id: SharedString,
    /// What it is, in a word or two: Permission, Stuck, Ready to accept.
    pub kind: SharedString,
    pub title: SharedString,
    /// A quiet line under the title.
    pub meta: Option<SharedString>,
    /// How long it has waited, as words: 4m ago.
    pub at: Option<SharedString>,
    /// It is what the window already shows: listed, but not a way in.
    pub here: bool,
    pub on_open: Option<Act>,
}

/// What a story's JSON gives a status, beside its handlers and `needs`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkStatusProps {
    /// Without it, or with none, nothing is said of what runs.
    pub running: u32,
    pub yours: u32,
    /// The dot rings, for a place where what needs you is meant to pull the eye.
    pub ring: bool,
    pub align: PreviewAlign,
    /// The count as the words of the chip it sits in.
    pub bare: bool,
}

/// The project's work in two words: `WorkStatus::new("work", props).on_yours(…).needs(…)`.
#[derive(IntoElement)]
pub struct WorkStatus {
    id: ElementId,
    props: WorkStatusProps,
    needs: Vec<WorkNeed>,
    on_yours: Option<Act>,
    style: StyleRefinement,
}

impl WorkStatus {
    pub fn new(id: impl Into<ElementId>, props: WorkStatusProps) -> WorkStatus {
        WorkStatus {
            id: id.into(),
            props,
            needs: Vec::new(),
            on_yours: None,
            style: StyleRefinement::default(),
        }
    }

    /// Open the first call that waits on you. Without it, the count is words, not a button.
    pub fn on_yours(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> WorkStatus {
        self.on_yours = Some(Rc::new(on));
        self
    }

    /// What waits on you, shown while the count is pointed at; without them, no preview.
    pub fn needs(mut self, needs: Vec<WorkNeed>) -> WorkStatus {
        self.needs = needs;
        self
    }
}

impl Styled for WorkStatus {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for WorkStatus {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.work_status;
        let id = self.id.clone();
        let WorkStatusProps {
            running,
            yours,
            ring,
            align,
            bare,
        } = self.props;
        let mut status = el(&STYLES, "status").tag("span").refine(&self.style);
        if running > 0 {
            status = status.child(
                el(&STYLES, "running")
                    .tag("span")
                    // Over the bar's tabs where they run into it, which its words are under: the web's dot is positioned.
                    .child(
                        El::new()
                            .style("position", "relative")
                            .style("z-index", "1")
                            .element(LiveDot::new((id.clone(), "running"))),
                    )
                    .text(t.running(f64::from(running))),
            );
        }
        let said = t.yours(f64::from(yours));
        let said_name = SharedString::from(said.clone());
        status.child(if yours == 0 {
            el(&STYLES, "none").tag("span").text(t.none)
        } else {
            let content =
                move |inside: El| {
                    if bare {
                        inside.text(said.clone())
                    } else {
                        inside
                            .child(el(&STYLES, "dot").tag("span").styling(
                                LiveDot::new((id.clone(), "yours")).signal(true).ping(ring),
                            ))
                            .text(said.clone())
                    }
                };
            match self.on_yours {
                None => {
                    let mut words = El::new().tag("span");
                    if !bare {
                        words = el(&STYLES, "yoursText").tag("span");
                    }
                    content(words)
                }
                Some(on_yours) if self.needs.is_empty() => {
                    let count = Count {
                        id: (self.id.clone(), "count").into(),
                        bare,
                        name: said_name.clone(),
                        content: Rc::new(content),
                        on_click: on_yours,
                        on_arrow_down: None,
                        focus: None,
                        expanded: None,
                    };
                    El::new().element(count)
                }
                Some(on_yours) => {
                    let count = Count {
                        id: (self.id.clone(), "count").into(),
                        bare,
                        name: said_name.clone(),
                        content: Rc::new(content),
                        on_click: on_yours,
                        on_arrow_down: None,
                        focus: None,
                        expanded: None,
                    };
                    El::new().element(preview(&self.id, count, self.needs, align, t, window, cx))
                }
            }
        })
    }
}

type Content = Rc<dyn Fn(El) -> El>;

/// The count as a way in: the bar's strong action button, or bare, the chip's own words.
struct Count {
    id: ElementId,
    bare: bool,
    /// Its words, which name it.
    name: SharedString,
    content: Content,
    on_click: Act,
    /// ArrowDown on it: opens what it counts.
    on_arrow_down: Option<Act>,
    focus: Option<FocusHandle>,
    expanded: Option<bool>,
}

impl althar_kit::primitives::Presses for Count {}

impl Opener for Count {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        self.focus = Some(opening.focus);
        self.expanded = opening.expanded;
        (CountButton(self).into_any_element(), true)
    }
}

impl IntoElement for Count {
    type Element = <CountButton as IntoElement>::Element;

    fn into_element(self) -> Self::Element {
        CountButton(self).into_element()
    }
}

#[derive(IntoElement)]
struct CountButton(Count);

impl RenderOnce for CountButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Count {
            id,
            bare,
            name,
            content,
            on_click,
            on_arrow_down,
            focus,
            expanded,
        } = self.0;
        let (root, pointer) = Pressable {
            on_click: Some(
                Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on_click(window, cx)
                }) as ClickHandler,
            ),
            focus,
            expanded,
            ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        let root = match on_arrow_down {
            Some(open) => root.aria_keyshortcuts("ArrowDown").on_key_down(
                move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "down" {
                        window.prevent_default();
                        open(window, cx);
                    }
                },
            ),
            None => root,
        };
        let button = if bare {
            el(&STYLES, "bare")
        } else {
            el(&ACTION, "action strong")
        };
        let button = button
            .tag("button")
            .id(id)
            .pointer(pointer)
            .on(root)
            .observed();
        let button = match expanded {
            Some(open) => button.attr("aria-expanded", if open { "true" } else { "false" }),
            None => button,
        };
        let inner = if bare {
            content(button)
        } else {
            button.child(content(El::new().tag("span")))
        };
        inner.finish(|host| {
            host.aria(Aria {
                has_popup: None::<HasPopup>,
                ..Aria::default()
            })
            .observe()
            .into_any_element()
        })
    }
}

/// The count with what it counts beside it.
fn preview(
    id: &ElementId,
    mut count: Count,
    needs: Vec<WorkNeed>,
    align: PreviewAlign,
    t: WorkStatusText,
    window: &mut Window,
    cx: &mut App,
) -> Popover {
    // Open as pointing, ArrowDown or Escape leave it: kept here so ArrowDown on the count can open it.
    let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| false);
    // Asked for by the keyboard: shutting then gives focus back to the count; pointed at, focus stays where it was.
    let by_keyboard = window
        .use_keyed_state((id.clone(), "by-keyboard"), cx, |_, _| {
            Rc::new(Cell::new(false))
        })
        .read(cx)
        .clone();
    count.on_arrow_down = Some(Rc::new({
        let open = open.downgrade();
        let by_keyboard = by_keyboard.clone();
        move |window, cx| {
            by_keyboard.set(true);
            if let Some(open) = open.upgrade() {
                open.update(cx, |open, _| *open = true);
                window.refresh();
            }
        }
    }));
    let shown = *open.read(cx);
    let rows: Vec<FocusHandle> = needs
        .iter()
        .map(|need| {
            focus_handle(
                &(id.clone(), SharedString::from(format!("row-{}", need.id))).into(),
                window,
                cx,
            )
        })
        .collect();
    // The web's preview is a portal at the page's end: it takes nothing from where the count stands, such as a header's
    // words kept to one line.
    let mut list = el(&STYLES, "needs")
        .tag("ul")
        .style("white-space", "normal")
        .on(div()
            .id((id.clone(), "needs"))
            .role(Role::List)
            .aria_label(t.preview))
        .observed();
    for (index, need) in needs.into_iter().enumerate() {
        list = list.child(row(
            id,
            index,
            need,
            rows.clone(),
            open.downgrade(),
            t,
            window,
            cx,
        ));
    }
    Popover::new((id.clone(), "preview"), count, "")
        .open(shown)
        .on_open_change({
            let by_keyboard = by_keyboard.clone();
            move |next, window, cx| {
                // Opened by the pointer's rest, not the keyboard's ask.
                if next {
                    by_keyboard.set(false);
                }
                open.update(cx, |open, _| *open = next);
                window.refresh();
            }
        })
        // `className={s.preview}`, `OPEN_DELAY` and `CLOSE_DELAY`, and `onCloseAutoFocus`: back to the count only where
        // the keyboard asked for it.
        // `<P.Anchor>`: the count is where the preview stands, and a press of it is the count's own (`onYours`).
        .anchor_only(true)
        .part("preview")
        .hover_delays(Duration::from_millis(180), Duration::from_millis(160))
        .return_focus(move |_| by_keyboard.replace(false))
        .placement(Placement::Below)
        .align(match align {
            PreviewAlign::Start => Align::Start,
            PreviewAlign::End => Align::End,
        })
        .width(300.)
        .padded(false)
        .hover(true)
        .initial_focus(InitialFocus::First)
        .child(
            El::new()
                // `data-align`, as Radix says on the box round the list.
                .attr(
                    "data-align",
                    match align {
                        PreviewAlign::Start => "start",
                        PreviewAlign::End => "end",
                    },
                )
                .on(div()
                    .id((id.clone(), "rows"))
                    .p(px(5.))
                    .max_h(px(420.))
                    .overflow_y_scroll())
                .child(list),
        )
}

/// One need: a way into its own, or, where it is already on screen, only said.
#[allow(clippy::too_many_arguments)]
fn row(
    id: &ElementId,
    index: usize,
    need: WorkNeed,
    rows: Vec<FocusHandle>,
    open: gpui_kit::WeakEntity<bool>,
    t: WorkStatusText,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let at = if need.here {
        Some(SharedString::from(t.here))
    } else {
        need.at.clone()
    };
    let inside = |holder: El| {
        let mut head = el(&STYLES, "needHead")
            .tag("span")
            .child(el(&STYLES, "kind").tag("span").text(need.kind.clone()));
        if let Some(at) = at.clone().filter(|at| !at.is_empty()) {
            head = head.child(el(&STYLES, "at").tag("span").text(at));
        }
        let mut holder = holder
            .child(head)
            .child(el(&STYLES, "title").tag("span").text(need.title.clone()));
        if let Some(meta) = need.meta.clone().filter(|meta| !meta.is_empty()) {
            holder = holder.child(el(&STYLES, "meta").tag("span").text(meta));
        }
        holder
    };
    let item = El::new()
        .tag("li")
        .on(div()
            .id((id.clone(), SharedString::from(format!("item-{}", need.id))))
            .role(Role::ListItem))
        .observed();
    if need.here {
        return item.child(inside(el(&STYLES, "need here")));
    }
    let row_id: ElementId = (id.clone(), SharedString::from(format!("row-{}", need.id))).into();
    let on_open = need.on_open.clone();
    let (root, pointer) = Pressable {
        on_click: Some(
            Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                // Choosing one closes the preview.
                if let Some(open) = open.upgrade() {
                    open.update(cx, |open, _| *open = false);
                    window.refresh();
                }
                if let Some(on) = &on_open {
                    on(window, cx);
                }
            }) as ClickHandler,
        ),
        focus: Some(rows[index].clone()),
        ..Pressable::new(
            row_id.clone(),
            [
                Some(&need.kind),
                at.as_ref(),
                Some(&need.title),
                need.meta.as_ref(),
            ]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .map(|part| part.as_ref())
            .collect::<Vec<_>>()
            .join(" ")
            .into(),
            forced::take(Kind::new("button")),
        )
    }
    .build(window, cx);
    let _ = cx;
    // The arrows, Home and End move between the rows, wrapping.
    let root = root.on_key_down(move |event: &KeyDownEvent, window, cx| {
        let last = rows.len() - 1;
        let to = match event.keystroke.key.as_str() {
            "down" => (index + 1) % rows.len(),
            "up" => (index + last) % rows.len(),
            "home" => 0,
            "end" => last,
            _ => return,
        };
        window.prevent_default();
        rows[to].focus(window, cx);
    });
    item.child(inside(
        el(&STYLES, "need")
            .tag("button")
            .id(row_id)
            .pointer(pointer)
            .on(root)
            .observed(),
    ))
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use althar_tokens as tokens;

    use super::*;
    use crate::offline::harness;

    type Opened = Rc<RefCell<Vec<String>>>;

    fn need(id: &str, title: &str, more: impl FnOnce(&mut WorkNeed), opened: &Opened) -> WorkNeed {
        let (opened, key) = (opened.clone(), id.to_string());
        let mut need = WorkNeed {
            id: id.to_string().into(),
            kind: "Permission".into(),
            title: title.to_string().into(),
            on_open: Some(Rc::new(move |_, _| opened.borrow_mut().push(key.clone()))),
            ..WorkNeed::default()
        };
        more(&mut need);
        need
    }

    fn needs(opened: &Opened) -> Vec<WorkNeed> {
        vec![
            need(
                "a",
                "Run the migration",
                |n| {
                    n.at = Some("4m ago".into());
                    n.meta = Some("Add a retry to checkout".into());
                },
                opened,
            ),
            need("b", "Push to main", |_| {}, opened),
            need(
                "c",
                "Accept the change",
                |n| {
                    n.kind = "Ready to accept".into();
                    n.at = Some("".into());
                },
                opened,
            ),
        ]
    }

    fn props(running: u32, yours: u32) -> WorkStatusProps {
        WorkStatusProps {
            running,
            yours,
            ..WorkStatusProps::default()
        }
    }

    fn shown(
        props: WorkStatusProps,
        way_in: Option<Rc<Cell<u32>>>,
        needs: Vec<WorkNeed>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        move |_, _| {
            let mut status = WorkStatus::new("work", props.clone()).needs(needs.clone());
            if let Some(count) = way_in.clone() {
                status = status.on_yours(move |_, _| count.set(count.get() + 1));
            }
            status.into_any_element()
        }
    }

    fn has(cx: &mut gpui_kit::VisualTestContext, role: Role) -> bool {
        harness::nodes(cx).iter().any(|n| n.node.role() == role)
    }

    /// The count, as the pointer finds it.
    fn count(cx: &mut gpui_kit::VisualTestContext) -> gpui_kit::Point<gpui_kit::Pixels> {
        let count = harness::nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::Button)
            .expect("the count is a button");
        harness::middle(&count)
    }

    /// Opens once the pointer rests on the count, after its own 180 ms, leaving the focus where it was.
    #[test]
    fn opens_once_the_pointer_rests_on_the_count() {
        let opened = Opened::default();
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            shown(props(0, 3), Some(Rc::new(Cell::new(0))), needs(&opened)),
        );
        let at = count(cx);
        crate::chrome_button::harness::hover(at, cx);
        harness::after(Duration::from_millis(170), cx);
        assert!(!has(cx, Role::List));
        harness::after(Duration::from_millis(10), cx);
        harness::after(tokens::ENTER, cx);
        assert!(has(cx, Role::List));
        // Pointed at, it opened beside what has focus: nothing in it took it.
        assert!(cx.update(|window, cx| window.focused(cx).is_none()));
    }

    /// Stays while the pointer goes from the count onto it, or presses the count, and goes 160 ms after the pointer
    /// leaves.
    #[test]
    fn stays_while_pointed_at_and_goes_once_the_pointer_leaves() {
        let opened = Opened::default();
        let yours = Rc::new(Cell::new(0));
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            shown(props(0, 3), Some(yours.clone()), needs(&opened)),
        );
        let at = count(cx);
        crate::chrome_button::harness::hover(at, cx);
        harness::after(Duration::from_millis(180), cx);
        harness::after(tokens::ENTER, cx);
        let list = harness::nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::List)
            .expect("the preview lists what needs you");
        // Off the count, then onto the preview, within the 160 ms it lingers.
        let away = gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(500.));
        crate::chrome_button::harness::hover(away, cx);
        crate::chrome_button::harness::hover(harness::middle(&list), cx);
        harness::after(Duration::from_millis(500), cx);
        assert!(has(cx, Role::List));
        // Pressing the count is not pressing outside it.
        harness::click(at, cx);
        assert_eq!(yours.get(), 1);
        assert!(has(cx, Role::List));
        crate::chrome_button::harness::hover(
            gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(500.)),
            cx,
        );
        harness::after(Duration::from_millis(150), cx);
        assert!(has(cx, Role::List));
        harness::after(Duration::from_millis(10), cx);
        harness::shut(cx);
        assert!(!has(cx, Role::List));
    }

    /// It is words, not a way in, without somewhere to go.
    #[test]
    fn is_words_without_somewhere_to_go() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, shown(props(2, 3), None, Vec::new()));
        assert!(!has(cx, Role::Button));
        let said = harness::texts(cx);
        assert!(said.contains(&"3 need you".to_string()), "{said:?}");
        assert!(said.contains(&"2 running".to_string()), "{said:?}");
    }

    /// It says when nothing here needs you, and isn't a button.
    #[test]
    fn says_when_nothing_needs_you() {
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            shown(
                props(0, 0),
                Some(Rc::new(Cell::new(0))),
                needs(&Opened::default()),
            ),
        );
        assert!(!has(cx, Role::Button));
        assert_eq!(harness::texts(cx), ["Nothing here needs you"]);
    }

    /// Rings the dot of what needs you only where asked, and never the running one: the ring is `.ping::after`,
    /// the dot's part that loops.
    #[test]
    fn rings_the_dot_of_what_needs_you_only_where_asked() {
        let rings = |ring: bool| {
            let mut app = harness::app();
            let cx = harness::open(
                &mut app,
                shown(
                    WorkStatusProps {
                        ring,
                        ..props(3, 1)
                    },
                    Some(Rc::new(Cell::new(0))),
                    Vec::new(),
                ),
            );
            cx.update(|window, _| althar_kit::observe::parts(window))
                .into_iter()
                .filter(|part| part.name == "dot::after")
                .count()
        };
        assert_eq!(rings(false), 0);
        assert_eq!(rings(true), 1);
    }

    /// With none to list it opens the first without a preview.
    #[test]
    fn opens_the_first_without_a_preview() {
        let (way_in, mut app) = (Rc::new(Cell::new(0)), harness::app());
        let cx = harness::open(
            &mut app,
            shown(props(0, 2), Some(way_in.clone()), Vec::new()),
        );
        let count = harness::node(cx, Role::Button, "2 need you");
        assert_eq!(count.node.is_expanded(), None);
        harness::click(harness::middle(&count), cx);
        assert_eq!(way_in.get(), 1);
        assert!(!has(cx, Role::Dialog));
    }

    fn open_by_keyboard(cx: &mut gpui_kit::VisualTestContext) {
        harness::keys("tab", cx);
        // Other keys leave it shut.
        harness::keys("up", cx);
        assert!(!has(cx, Role::List));
        harness::keys("down", cx);
        harness::after(tokens::ENTER, cx);
    }

    /// `ByKeyboard`: ArrowDown opens it with the focus on its first row, which the arrows, Home and End move along.
    #[test]
    fn opens_on_arrow_down_and_the_arrows_move_along_the_rows() {
        let opened = Opened::default();
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            shown(props(0, 3), Some(Rc::new(Cell::new(0))), needs(&opened)),
        );
        open_by_keyboard(cx);
        harness::node(cx, Role::List, "What needs you");
        assert_eq!(
            harness::node(cx, Role::Button, "3 need you")
                .node
                .is_expanded(),
            Some(true)
        );
        // Each time it opens, the focus is on the first row.
        for (keys, chosen) in [
            ("down", "b"),
            ("end", "c"),
            ("up", "c"),
            ("end down", "a"),
            ("end home", "a"),
        ] {
            for key in keys.split(' ') {
                harness::keys(key, cx);
            }
            harness::keys("enter", cx);
            assert_eq!(
                opened.borrow().last().map(String::as_str),
                Some(chosen),
                "{keys}"
            );
            // Choosing one closes the preview: open it again for the next.
            harness::shut(cx);
            harness::keys("down", cx);
            harness::after(tokens::ENTER, cx);
        }
    }

    /// Each row says its kind, how long it has waited and where it comes from.
    #[test]
    fn lists_each_with_its_kind_how_long_and_where_from() {
        let opened = Opened::default();
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            shown(props(0, 3), Some(Rc::new(Cell::new(0))), needs(&opened)),
        );
        open_by_keyboard(cx);
        let rows: Vec<String> = harness::nodes(cx)
            .iter()
            .filter(|n| n.node.role() == Role::Button && n.layer == 1)
            .filter_map(|n| n.node.label().map(str::to_string))
            .collect();
        assert_eq!(
            rows,
            [
                "Permission 4m ago Run the migration Add a retry to checkout",
                "Permission Push to main",
                "Ready to accept Accept the change",
            ]
        );
        let second = harness::node(cx, Role::Button, "Permission Push to main");
        harness::click(harness::middle(&second), cx);
        assert_eq!(*opened.borrow(), ["b"]);
        harness::shut(cx);
        assert!(!has(cx, Role::List));
    }

    /// Escape goes back to the count: ArrowDown on it opens the preview again.
    #[test]
    fn goes_back_to_the_count_on_escape() {
        let opened = Opened::default();
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            shown(props(0, 3), Some(Rc::new(Cell::new(0))), needs(&opened)),
        );
        open_by_keyboard(cx);
        harness::keys("down", cx);
        harness::keys("escape", cx);
        harness::shut(cx);
        assert!(!has(cx, Role::List));
        harness::keys("down", cx);
        harness::after(tokens::ENTER, cx);
        assert!(has(cx, Role::List));
    }

    /// `WithTheOneOnScreen`: the one already on screen is listed, with "This task", but isn't a way in.
    #[test]
    fn lists_the_one_on_screen_without_a_way_in() {
        let opened = Opened::default();
        let mut listed = needs(&opened);
        listed.push(need("d", "This one", |n| n.here = true, &opened));
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            shown(props(0, 3), Some(Rc::new(Cell::new(0))), listed),
        );
        open_by_keyboard(cx);
        assert!(harness::texts(cx).iter().any(|t| t == "This task"));
        let rows = harness::nodes(cx)
            .iter()
            .filter(|n| n.node.role() == Role::Button && n.layer == 1)
            .count();
        assert_eq!(rows, 3);
    }
}
