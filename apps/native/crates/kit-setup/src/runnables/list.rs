//! The list: what the project runs, in the person's order, and, long, searched and sorted by who added each.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use althar_kit::{
    css::el,
    foundations::IconName,
    primitives::{
        Field, HeadingLevel, IconButton, IconButtonSize, IconButtonTone, LinkButton, Problem,
        Segmented, SegmentedOption,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, DispatchPhase, ElementId, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
};
use serde::Deserialize;

use crate::empty_state::EmptyState;

use super::{Dragged, ListedRunnable, RunFrom, STYLES, follow, moved, place_of, sub};

type Named = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

pub(super) type OnIds = Rc<dyn Fn(&[SharedString], &mut Window, &mut App)>;

/// Who said how each runs, as a long list sorts them out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    All,
    Person,
    Repository,
    Agents,
}

impl RunKind {
    fn as_str(self) -> &'static str {
        match self {
            RunKind::All => "all",
            RunKind::Person => "person",
            RunKind::Repository => "repository",
            RunKind::Agents => "agents",
        }
    }

    fn from_value(value: &str) -> RunKind {
        match value {
            "person" => RunKind::Person,
            "repository" => RunKind::Repository,
            "agents" => RunKind::Agents,
            _ => RunKind::All,
        }
    }
}

/// The kind a row is of; `None` where it doesn't say who added it.
pub fn kind_of(from: Option<RunFrom>) -> Option<RunKind> {
    match from? {
        RunFrom::Coordinator | RunFrom::Agent => Some(RunKind::Agents),
        RunFrom::Person => Some(RunKind::Person),
        RunFrom::Repository => Some(RunKind::Repository),
    }
}

/// Past this many, the list is long: it can be searched and sorted by who added each, and shows this many until asked
/// for all.
pub const LONG_LIST: usize = 8;

fn level_of(rank: Option<u8>) -> HeadingLevel {
    match rank {
        Some(1) => HeadingLevel::H1,
        Some(2) => HeadingLevel::H2,
        Some(4) => HeadingLevel::H4,
        Some(5) => HeadingLevel::H5,
        Some(6) => HeadingLevel::H6,
        _ => HeadingLevel::H3,
    }
}

/// What a story's JSON gives the list beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunnableListProps {
    /// What the project runs, in its order: the first is its default.
    pub runnables: Vec<ListedRunnable>,
    /// What went wrong ordering or removing one.
    pub error: Option<SharedString>,
    /// The rank of the heading that says there is nothing yet.
    pub heading_level: Option<u8>,
}

/// What the list keeps across frames.
#[derive(Clone, Debug, Default)]
struct Kept {
    find: SharedString,
    /// Makes a new field of the search, to empty it.
    cleared: usize,
    kind: Option<RunKind>,
    all: bool,
    /// The order it was put in shows until the list it is given changes, or says what went wrong.
    put: Option<(String, Vec<SharedString>)>,
    /// The row picked up, until it is let go.
    pub dragged: Option<Dragged>,
}

/// Moves the row at the first place to the second.
type Order = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

/// Where each row in sight stands, as last drawn.
type Rows = Rc<RefCell<Vec<Bounds<Pixels>>>>;

/// Picks up the row at `from` as the pointer goes down at `y`.
fn pick_up(
    kept: &Entity<Kept>,
    rows: &Rows,
    ids: &[SharedString],
    from: usize,
    y: f32,
    cx: &mut App,
) {
    let rows: Vec<(f32, f32)> = rows
        .borrow()
        .iter()
        .map(|bounds| (bounds.top().into(), bounds.size.height.into()))
        .collect();
    kept.update(cx, |kept, cx| {
        kept.dragged = Some(Dragged {
            pointer: 0,
            ids: ids.to_vec(),
            from,
            y,
            rows,
            dy: 0.,
            to: from,
            lifted: false,
        });
        cx.notify();
    });
}

/// While a row is held: the window's moves carry it, its release drops it where it would land, and Escape puts it back
/// where it was, leaving a dialog around it open.
fn held(kept: &Entity<Kept>, order: Order, window: &mut Window, cx: &mut App) {
    window.on_mouse_event({
        let kept = kept.clone();
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let held = event.pressed_button == Some(MouseButton::Left);
            kept.update(cx, |kept, cx| {
                let Some(dragged) = &mut kept.dragged else {
                    return;
                };
                if !held {
                    // Its release was missed: it goes back where it was.
                    kept.dragged = None;
                } else {
                    let (dy, to) = follow(dragged, event.position.y.into());
                    dragged.dy = dy;
                    dragged.to = to;
                    dragged.lifted |= dy.abs() > 3.;
                }
                cx.notify();
            });
            window.refresh();
        }
    });
    window.on_mouse_event({
        let kept = kept.clone();
        move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                return;
            }
            let Some(dragged) = kept.update(cx, |kept, cx| {
                cx.notify();
                kept.dragged.take()
            }) else {
                return;
            };
            let to = follow(&dragged, event.position.y.into()).1;
            order(dragged.from, to, window, cx);
            window.refresh();
        }
    });
    window.use_passing_state(("runnable-escape", kept.entity_id()), cx, |window, cx| {
        let kept = kept.clone();
        // The app hears every window's keys: another's Escape is its own.
        let here = window.window_handle();
        cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key != "escape"
                || window.window_handle() != here
                || kept.read(cx).dragged.is_none()
            {
                return;
            }
            cx.stop_propagation();
            kept.update(cx, |kept, cx| {
                kept.dragged = None;
                cx.notify();
            });
            window.refresh();
        })
    });
}

/// What the project runs, in the person's order, the first its default: dragged into another order by a row's grip or
/// its words, or moved with the arrow keys on its grip; made the default, changed or removed from its row. On a page
/// of the project's settings, or in the dialog with the whole list.
#[derive(IntoElement)]
pub struct RunnableList {
    id: ElementId,
    props: RunnableListProps,
    on_order: Option<OnIds>,
    on_default: Option<Named>,
    on_edit: Option<Named>,
    on_remove: Option<Named>,
    /// Set while a row is held, for the dialog it is in: Escape then puts the row back, and leaves the dialog open.
    pub(super) holding: Rc<Cell<bool>>,
}

impl RunnableList {
    pub fn new(id: impl Into<ElementId>, props: RunnableListProps) -> RunnableList {
        RunnableList {
            id: id.into(),
            props,
            holding: Rc::default(),
            on_order: None,
            on_default: None,
            on_edit: None,
            on_remove: None,
        }
    }

    /// Puts them in a new order, every one by id: the first is the default.
    pub fn on_order(
        mut self,
        on: impl Fn(&[SharedString], &mut Window, &mut App) + 'static,
    ) -> RunnableList {
        self.on_order = Some(Rc::new(on));
        self
    }

    /// Makes one the default: first in the list.
    pub fn on_default(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RunnableList {
        self.on_default = Some(Rc::new(on));
        self
    }

    pub fn on_edit(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RunnableList {
        self.on_edit = Some(Rc::new(on));
        self
    }

    pub fn on_remove(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RunnableList {
        self.on_remove = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for RunnableList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.setup.runnable_list;
        let id = self.id;
        let props = self.props;
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        let mut now = kept.read(cx).clone();

        // The order it was put in shows until the list it is given changes, or says what went wrong.
        let given = props
            .runnables
            .iter()
            .map(|one| one.id.to_string())
            .chain([props.error.as_deref().unwrap_or("").to_string()])
            .collect::<Vec<_>>()
            .join("\n");
        let shown: Vec<&ListedRunnable> = match &now.put {
            Some((was, ids)) if *was == given => ids
                .iter()
                .flat_map(|id| props.runnables.iter().filter(move |one| one.id == *id))
                .collect(),
            _ => props.runnables.iter().collect(),
        };
        let ids: Vec<SharedString> = shown.iter().map(|one| one.id.clone()).collect();
        // One added, dropped or put elsewhere while a row is held: it goes back where it is now, so no other is moved in
        // its place.
        if now.dragged.take_if(|dragged| dragged.ids != ids).is_some() {
            kept.update(cx, |kept, _| kept.dragged = None);
        }
        self.holding.set(now.dragged.is_some());
        let long = shown.len() > LONG_LIST;
        // The kinds there are: sorting by who added each is offered where there are two or more.
        let kinds: Vec<RunKind> = [RunKind::Person, RunKind::Repository, RunKind::Agents]
            .into_iter()
            .filter(|kind| shown.iter().any(|one| kind_of(one.from) == Some(*kind)))
            .collect();
        let picked = now
            .kind
            .filter(|kind| kinds.contains(kind))
            .unwrap_or(RunKind::All);
        let sought = now.find.trim().to_lowercase();
        let narrowed = long && (!sought.is_empty() || picked != RunKind::All);
        // Each with where it stands in the whole list: the first is the default, wherever it shows.
        let matching: Vec<(usize, &ListedRunnable)> = shown
            .iter()
            .enumerate()
            .filter(|(_, one)| {
                !narrowed
                    || ((picked == RunKind::All || kind_of(one.from) == Some(picked))
                        && format!(
                            "{} {} {}",
                            one.name.as_deref().unwrap_or(""),
                            one.command,
                            one.about
                        )
                        .to_lowercase()
                        .contains(&sought))
            })
            .map(|(index, one)| (index, *one))
            .collect();
        let listed: Vec<(usize, &ListedRunnable)> = if long && !now.all {
            matching.iter().take(LONG_LIST).copied().collect()
        } else {
            matching.clone()
        };

        let rows: Rows = window
            .use_keyed_state((id.clone(), "rows"), cx, |_, _| Rows::default())
            .read(cx)
            .clone();
        // Drawn as moving once it has gone far enough to be a drag, not a press.
        let moving = now.dragged.clone().filter(|dragged| dragged.lifted);
        let on_order = self.on_order;
        // Moves the row at `from` to `to` among those in sight; only the rows in sight move, so none goes where it
        // can't be seen.
        let order = {
            let (kept, ids, given, shown_count) =
                (kept.clone(), ids.clone(), given.clone(), listed.len());
            Rc::new(
                move |from: usize, to: usize, window: &mut Window, cx: &mut App| {
                    if narrowed || to == from || to >= shown_count {
                        return;
                    }
                    let next = moved(&ids, from, to);
                    kept.update(cx, |kept, _| kept.put = Some((given.clone(), next.clone())));
                    if let Some(on) = &on_order {
                        on(&next, window, cx);
                    }
                    window.refresh();
                },
            )
        };

        let mut out: Vec<AnyElement> = Vec::new();
        if long {
            let find_label = t.find(shown.len() as f64);
            let find = Field::new(sub(&id, format!("find-{}", now.cleared)))
                .search()
                .aria_label(find_label.clone())
                .placeholder(find_label)
                .default_value(now.find.to_string())
                .on_change({
                    let kept = kept.clone();
                    move |value, window, cx| {
                        let value = value.clone();
                        kept.update(cx, |kept, _| kept.find = value);
                        window.refresh();
                    }
                });
            let mut tools = el(&STYLES, "tools").child(el(&STYLES, "find").styling(find));
            if kinds.len() > 1 {
                tools = tools.element(
                    Segmented::new(
                        sub(&id, "kinds"),
                        [RunKind::All]
                            .into_iter()
                            .chain(kinds.iter().copied())
                            .map(|kind| {
                                SegmentedOption::new(
                                    kind.as_str(),
                                    match kind {
                                        RunKind::All => t.kind.all,
                                        RunKind::Person => t.kind.person,
                                        RunKind::Repository => t.kind.repository,
                                        RunKind::Agents => t.kind.agents,
                                    },
                                )
                            })
                            .collect(),
                        Some(picked.as_str().into()),
                    )
                    .label(t.kinds)
                    .on_change({
                        let kept = kept.clone();
                        move |value, window, cx| {
                            kept.update(cx, |kept, _| {
                                kept.kind = Some(RunKind::from_value(&value))
                            });
                            window.refresh();
                        }
                    }),
                );
            }
            out.push(tools.into_any_element());
        }

        if shown.is_empty() {
            out.push(
                EmptyState::new(sub(&id, "none"), t.empty, t.empty_line)
                    .icon(IconName::Play)
                    .heading_level(level_of(props.heading_level))
                    .into_any_element(),
            );
        } else if listed.is_empty() {
            let kept = kept.clone();
            out.push(
                el(&STYLES, "none")
                    .tag("p")
                    .text(format!("{} ", t.none_found))
                    .inline(LinkButton::new(sub(&id, "clear"), t.clear).on_click(
                        move |_, window, cx| {
                            kept.update(cx, |kept, _| {
                                kept.find = SharedString::default();
                                kept.cleared += 1;
                                kept.kind = None;
                            });
                            window.refresh();
                        },
                    ))
                    .into_any_element(),
            );
        } else {
            rows.borrow_mut().resize(listed.len(), Bounds::default());
            let mut items = Vec::new();
            for (at, (index, one)) in listed.iter().enumerate() {
                let label = one.name.clone().unwrap_or_else(|| one.command.clone());
                let place = moving
                    .as_ref()
                    .map_or(*index, |drag| place_of(at, drag.from, drag.to));
                let lifted = moving.as_ref().is_some_and(|drag| drag.from == at);
                // The one dragged follows the pointer; those it passed make way for it.
                let by = moving.as_ref().map_or(0., |drag| {
                    if lifted {
                        drag.dy
                    } else {
                        (place as f32 - at as f32)
                            * drag.rows.get(drag.from).map_or(0., |row| row.1)
                    }
                });
                let row_id = sub(&id, format!("row-{}", one.id));
                let grip_focus =
                    window.use_keyed_state((row_id.clone(), "grip-focus"), cx, |_, cx| {
                        cx.focus_handle()
                    });
                let grip_focus: FocusHandle = grip_focus.read(cx).clone();
                let grip: AnyElement = if narrowed {
                    // Searched or sorted, the list isn't in its order: nothing to drag until it is.
                    el(&STYLES, "gripless").tag("span").into_any_element()
                } else {
                    el(&STYLES, "grip")
                        .styling(
                            IconButton::new(sub(&row_id, "grip"), IconName::Grip, t.r#move(&label))
                                .size(IconButtonSize::Small)
                                .kbd(t.move_keys)
                                .tooltip_shut(now.dragged.is_some())
                                .track_focus(&grip_focus),
                        )
                        .into_any_element()
                };
                let by_key = {
                    let (order, grip_focus) = (order.clone(), grip_focus.clone());
                    move |event: &gpui_kit::KeyDownEvent, window: &mut Window, cx: &mut App| {
                        if !grip_focus.is_focused(window) {
                            return;
                        }
                        let step: isize = match event.keystroke.key.as_str() {
                            "up" => -1,
                            "down" => 1,
                            _ => return,
                        };
                        cx.stop_propagation();
                        let to = at as isize + step;
                        if to >= 0 {
                            order(at, to as usize, window, cx);
                        }
                    }
                };
                // A row is picked up by its grip or its words, not by its buttons.
                let press = {
                    let (kept, rows, ids) = (kept.clone(), rows.clone(), ids.clone());
                    move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                        if !narrowed {
                            window.prevent_default();
                            pick_up(&kept, &rows, &ids, at, event.position.y.into(), cx);
                        }
                    }
                };
                let grip: AnyElement = match narrowed {
                    true => grip,
                    false => div()
                        .flex()
                        .on_mouse_down(MouseButton::Left, press.clone())
                        .child(grip)
                        .into_any_element(),
                };
                // Its one column is the words' width, never its longest command's: the web's grid takes nothing from
                // a line that cuts itself short.
                let mut words_el = el(&STYLES, "words")
                    .tag("span")
                    .style("grid-template-columns", "minmax(0, 1fr)")
                    .on(div()
                        .id(sub(&row_id, "words"))
                        .on_mouse_down(MouseButton::Left, press));
                if let Some(name) = &one.name {
                    words_el = words_el.child(el(&STYLES, "name").tag("span").text(name.clone()));
                }
                words_el = words_el.child(
                    el(&STYLES, "line")
                        .tag("span")
                        .child(
                            el(&STYLES, "command")
                                .tag("code")
                                .attr("title", one.command.clone())
                                .text(one.command.clone()),
                        )
                        .child(el(&STYLES, "about").tag("span").text(one.about.clone())),
                );
                let default: AnyElement = if place == 0 {
                    el(&STYLES, "default")
                        .tag("span")
                        .text(t.default)
                        .into_any_element()
                } else {
                    let (on, rid) = (self.on_default.clone(), one.id.clone());
                    LinkButton::new(sub(&row_id, "default"), t.make_default)
                        .reveal(true)
                        .on_click(move |_, window, cx| {
                            if let Some(on) = &on {
                                on(&rid, window, cx);
                            }
                        })
                        .into_any_element()
                };
                let (on_edit, rid) = (self.on_edit.clone(), one.id.clone());
                let edit = IconButton::new(sub(&row_id, "edit"), IconName::Pencil, t.edit(&label))
                    .size(IconButtonSize::Small)
                    .on_click(move |_, window, cx| {
                        if let Some(on) = &on_edit {
                            on(&rid, window, cx);
                        }
                    });
                let (on_remove, rid) = (self.on_remove.clone(), one.id.clone());
                let remove =
                    IconButton::new(sub(&row_id, "remove"), IconName::Close, t.remove(&label))
                        .size(IconButtonSize::Small)
                        .tone(IconButtonTone::Danger)
                        .on_click(move |_, window, cx| {
                            if let Some(on) = &on_remove {
                                on(&rid, window, cx);
                            }
                        });
                let mut item = el(&STYLES, if lifted { "item lifted" } else { "item" })
                    .tag("li")
                    .on(div()
                        .id(row_id.clone())
                        .role(Role::ListItem)
                        .on_key_down(by_key))
                    .observed()
                    .style("position", "relative")
                    .element(grip)
                    .child(words_el)
                    .element(default)
                    .element(edit)
                    .element(remove)
                    .element({
                        let rows = rows.clone();
                        canvas(
                            move |bounds, _, _| {
                                if let Some(row) = rows.borrow_mut().get_mut(at) {
                                    *row = bounds;
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                    });
                if by != 0. {
                    item = item.style("transform", format!("translateY({by}px)"));
                }
                items.push(item);
            }
            let class = match (long, moving.is_some()) {
                (true, true) => "list dense sorting",
                (true, false) => "list dense",
                (false, true) => "list sorting",
                (false, false) => "list",
            };
            out.push(
                el(&STYLES, class)
                    .tag("ol")
                    .on(div().id(sub(&id, "list")).role(Role::List))
                    .observed()
                    .children(items)
                    .into_any_element(),
            );
        }

        if now.dragged.is_some() {
            let (kept, order) = (kept.clone(), order.clone());
            out.push(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, cx| held(&kept, order, window, cx),
                )
                .absolute()
                .size_0()
                .into_any_element(),
            );
        }

        if long && matching.len() > LONG_LIST {
            let kept = kept.clone();
            out.push(
                el(&STYLES, "more")
                    .tag("p")
                    .inline(
                        LinkButton::new(
                            sub(&id, "all"),
                            if now.all {
                                t.show_fewer.to_string()
                            } else {
                                t.show_all(matching.len() as f64)
                            },
                        )
                        .expanded(now.all)
                        .on_click(move |_, window, cx| {
                            kept.update(cx, |kept, _| kept.all = !kept.all);
                            window.refresh();
                        }),
                    )
                    .into_any_element(),
            );
        }
        if let Some(error) = props.error {
            out.push(Problem::new(sub(&id, "error"), error).into_any_element());
        }
        // The list is a fragment: its parts stand where the consumer puts it.
        let mut fragment = div().flex().flex_col();
        fragment = fragment.children(out);
        fragment
    }
}
