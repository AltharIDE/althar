//! `chrome/Finder`: finding a task by what it was about. A field, and the tasks it finds as it is typed in, best
//! first; with nothing typed, the ones changed last. Each says its title, where it stands in a word, the project it is
//! in where the search crosses projects, its pull request, and what matched besides its title, quietly, the matched
//! words darker. A modal the consumer mounts to open; you arrive typing. The field keeps focus throughout (a
//! combobox over a listbox): the arrows move along the tasks, Enter opens the one you are on, Escape closes it.
//!
//! The consumer searches as the words change and passes what it found. While the next answer comes (`searching`), the
//! last one stays, so the list never empties and fills again between keys.
//!
//! Differences from the web, said where they are:
//! - The words typed are the field's own (`defaultQuery`); a controlled `query` that differs from them is not pushed
//!   back into the field, since a consumer here answers a change a frame later and would undo what was just typed.
//! - The field's node is a textbox, not a combobox (the kit's `Field` has one role), and it says no
//!   `aria-activedescendant`: the option that is on carries `aria-selected`.
//! - Enter that ends composing a character is not told apart: GPUI's input handles composition itself.
//! - The scrim and box are drawn as one layer over the window, deferred; nothing hands focus back to what had it
//!   when the consumer stops drawing the finder, which is the consumer's (`return_focus` of its own).

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, HasPopup},
    css::{El, Module, el},
    foundations::{FoundState, Icon, IconName, ProjectInk, ProjectMark},
    observe::Observe as _,
    primitives::{Kbd, LineInput, VisuallyHidden},
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, Focusable as _, GlobalElementId,
    InspectorElementId, InteractiveElement, IntoElement, KeyDownEvent, LayoutId, MouseButton,
    ParentElement as _, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, anchored,
    base::input::{InputEditorStyle, InputEvent, InputState},
    deferred, div, point,
    prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("chrome/Finder/Finder.module.css");

/// A stretch of what matched: the words that matched what was typed are `hit`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FoundPart {
    pub text: String,
    pub hit: bool,
}

/// The project a task is in, where the search crosses projects.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundProject {
    pub seed: String,
    pub ink: ProjectInk,
    pub name: String,
}

/// A task as the finder lists it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundRow {
    pub id: String,
    pub title: String,
    pub state: FoundState,
    pub project: Option<FoundProject>,
    /// Its pull request, as its host writes it: #143, !12.
    pub pull_request: Option<String>,
    /// What matched besides its title, a few words either side.
    pub matched: Option<Vec<FoundPart>>,
}

/// What a story's JSON gives a finder, beside its handlers and words.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FinderProps {
    /// What was found for the words; none before the first answer.
    pub results: Option<Vec<FoundRow>>,
    /// An answer for newer words is on its way: what is shown is the last one's.
    pub searching: bool,
    pub default_query: String,
}

/// The words a consumer gives in place of the finder's (`text`).
#[derive(Clone, Default)]
pub struct FinderWords {
    pub search: Option<SharedString>,
    pub count: Option<Rc<dyn Fn(usize) -> String>>,
}

type OnQuery = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnOpen = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// The finder: `Finder::new("finder", on_open, on_close).props(…)`.
#[derive(IntoElement)]
pub struct Finder {
    id: ElementId,
    props: FinderProps,
    text: FinderWords,
    on_query_change: Option<OnQuery>,
    on_open: OnOpen,
    on_close: OnClose,
}

impl Finder {
    pub fn new(
        id: impl Into<ElementId>,
        on_open: impl Fn(&str, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Finder {
        Finder {
            id: id.into(),
            props: FinderProps::default(),
            text: FinderWords::default(),
            on_query_change: None,
            on_open: Rc::new(on_open),
            on_close: Rc::new(on_close),
        }
    }

    pub fn props(mut self, props: FinderProps) -> Finder {
        self.props = props;
        self
    }

    pub fn results(mut self, results: Option<Vec<FoundRow>>) -> Finder {
        self.props.results = results;
        self
    }

    pub fn searching(mut self, searching: bool) -> Finder {
        self.props.searching = searching;
        self
    }

    pub fn default_query(mut self, query: impl Into<String>) -> Finder {
        self.props.default_query = query.into();
        self
    }

    pub fn text(mut self, text: FinderWords) -> Finder {
        self.text = text;
        self
    }

    /// Every change to the words: search for them.
    pub fn on_query_change(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Finder {
        self.on_query_change = Some(Rc::new(on));
        self
    }
}

/// What the finder keeps across frames.
struct Kept {
    /// The task the arrows are on (as the pointer puts it too).
    active: usize,
    /// Enter pressed on words not searched yet: open the first of what they find, once it comes.
    opening: bool,
    /// What the field holds: told by its changes, since the field's own state is kept under the layer's ids.
    words: String,
    /// Focus goes to the field as it is first drawn.
    focus: Rc<Cell<bool>>,
    subscription: Option<Subscription>,
}

fn state_word(state: FoundState) -> &'static str {
    let said = words().kit.chrome.finder.state;
    match state {
        FoundState::Running => said.running,
        FoundState::Yours => said.you,
        FoundState::Ready => said.ready,
        FoundState::Planned => said.planned,
        FoundState::Kept => said.kept,
        FoundState::Stopped => said.stopped,
        FoundState::Merged => said.merged,
        FoundState::Done => said.done,
        FoundState::Abandoned => said.abandoned,
    }
}

/// The colour of a state's word: cobalt for work under way, violet for what waits on you, quiet for the rest.
fn tone_of(state: FoundState) -> &'static str {
    match state {
        FoundState::Running => "state live",
        FoundState::Yours | FoundState::Ready => "state signal",
        _ => "state",
    }
}

impl RenderOnce for Finder {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.finder;
        let id = self.id.clone();
        let first = self.props.default_query.clone();
        let kept = window.use_keyed_state((id.clone(), "finder"), cx, move |_, _| Kept {
            active: 0,
            opening: false,
            words: first,
            focus: Rc::new(Cell::new(true)),
            subscription: None,
        });
        let typed_words = kept.read(cx).words.clone();
        let typed = !typed_words.trim().is_empty();
        let rows: &[FoundRow] = self.props.results.as_deref().unwrap_or(&[]);
        let at = kept.read(cx).active.min(rows.len().saturating_sub(1));
        let searching = self.props.searching;
        let answered = self.props.results.is_some() && !searching;
        let search_label: SharedString =
            self.text.search.clone().unwrap_or_else(|| t.search.into());

        // Enter on words not searched yet opens the first of what they find, once it comes.
        if kept.read(cx).opening && !searching {
            kept.update(cx, |kept, _| kept.opening = false);
            if let Some(first) = rows.first() {
                let (open, row) = (self.on_open.clone(), first.id.clone());
                window.defer(cx, move |window, cx| open(&row, window, cx));
            }
        }

        let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
        let keys = {
            let (kept, open, close) = (kept.clone(), self.on_open.clone(), self.on_close.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = &event.keystroke;
                if key.modifiers.modified() {
                    return;
                }
                let last = ids.len().saturating_sub(1);
                let at = kept.read(cx).active.min(last);
                match key.key.as_str() {
                    "down" => kept.update(cx, |kept, _| kept.active = (at + 1).min(last)),
                    "up" => kept.update(cx, |kept, _| kept.active = at.saturating_sub(1)),
                    "enter" => {
                        if searching {
                            kept.update(cx, |kept, _| kept.opening = true);
                        } else if let Some(chosen) = ids.get(at) {
                            open(chosen, window, cx);
                        }
                    }
                    "escape" => close(window, cx),
                    _ => return,
                }
                window.prevent_default();
                cx.stop_propagation();
                window.refresh();
            }
        };

        // The input is gpui-base's, as the kit's `Field` has it; the node round it is the combobox the web's `<input>`
        // is, which `Field` (a textbox) can't be.
        let line = {
            let (placeholder, first) = (search_label.clone(), self.props.default_query.clone());
            window.use_keyed_state((id.clone(), "line"), cx, move |window, cx| {
                let input = InputState::new(window, cx).placeholder(placeholder);
                match first.is_empty() {
                    true => input,
                    false => input.default_value(first),
                }
            })
        };
        let tokens = cx.theme().tokens;
        line.update(cx, |input, cx| {
            input.set_editor_style(InputEditorStyle {
                foreground: colour(tokens.t_1),
                muted_foreground: colour(tokens.t_3),
                caret: colour(tokens.t_1),
                selection: colour(tokens.selection),
                ..InputEditorStyle::default()
            });
            input.set_disabled(false, cx);
        });
        if kept.read(cx).subscription.is_none() {
            let (changed, on_query) = (kept.downgrade(), self.on_query_change.clone());
            let subscription = window.subscribe(&line, cx, move |state, event, window, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let query = state.read(cx).value().to_string();
                if let Some(kept) = changed.upgrade() {
                    kept.update(cx, |kept, _| {
                        kept.active = 0;
                        kept.words = query.clone();
                    });
                }
                if let Some(on_query) = &on_query {
                    on_query(&query, window, cx);
                }
                window.refresh();
            });
            kept.update(cx, |kept, _| kept.subscription = Some(subscription));
        }
        let handle = line.read(cx).focus_handle(cx);
        if kept.read(cx).focus.replace(false) {
            handle.focus(window, cx);
        }
        let field = div()
            .id((id.clone(), "search-field"))
            .track_focus(&handle)
            .role(Role::ComboBox)
            .aria_label(search_label.clone())
            .aria_expanded(!rows.is_empty())
            .when(!typed_words.is_empty(), |field| {
                field.aria_value(typed_words.clone())
            })
            .aria_placeholder(search_label.clone())
            .flex()
            .items_center()
            // The `<input>`'s box, which is a line of its own type high (below).
            .h_full()
            .cursor_text()
            .child(LineInput::new(&line))
            .aria(Aria {
                has_popup: Some(HasPopup::Listbox),
                ..Aria::default()
            })
            .observe();

        let said = (typed && answered).then(|| {
            if rows.is_empty() {
                t.none(typed_words.trim())
            } else {
                match &self.text.count {
                    Some(count) => count(rows.len()),
                    None => t.count(rows.len() as f64),
                }
            }
        });

        let list_name = if typed { t.results } else { t.recent };
        let mut results = el(&STYLES, "results").attr("aria-busy", searching.to_string());
        if !typed && !rows.is_empty() {
            results = results.child(
                el(&STYLES, "label")
                    .attr("aria-hidden", "true")
                    .text(t.recent),
            );
        }
        if !rows.is_empty() {
            let mut list = El::new()
                .id((id.clone(), "listbox"))
                .on(div()
                    .id((id.clone(), "listbox"))
                    .role(Role::ListBox)
                    .aria_label(list_name))
                .observed();
            for (index, row) in rows.iter().enumerate() {
                list = list.child(row_of(&id, index, row, index == at, &kept, &self.on_open));
            }
            results = results.child(list);
        }
        if typed && answered && rows.is_empty() {
            results = results.child(
                el(&STYLES, "empty")
                    .tag("p")
                    .text(t.none(typed_words.trim())),
            );
        }

        let foot = (!rows.is_empty()).then(|| {
            el(&STYLES, "foot")
                // `.dialog { overflow: hidden }` cuts the foot to the box's rounded corners; the engine clips to a
                // rectangle, so the foot is given the corners itself: the box's radius inside its border.
                .style("border-radius", "0 0 13px 13px")
                .attr("aria-hidden", "true")
                .child(
                    El::new()
                        .tag("span")
                        .element(Kbd::new(t.keys.up))
                        .element(Kbd::new(t.keys.down))
                        .text(t.r#move),
                )
                .child(
                    El::new()
                        .tag("span")
                        .element(Kbd::new(t.keys.enter))
                        .text(t.open),
                )
        });

        let dialog = el(&STYLES, "dialog")
            .global("ch-root")
            .id((id.clone(), "dialog"))
            // Placed by the box round it, not by `position: fixed` and a translate of half its width.
            .style("position", "relative")
            .style("top", "auto")
            .style("left", "auto")
            .style("transform", "none")
            .on(div()
                .id((id.clone(), "dialog"))
                .role(Role::Dialog)
                .aria_label(t.title)
                // A press in the box is not one on the scrim under it.
                .occlude()
                .capture_key_down(keys))
            // The page under it is not read while it is open, as Radix hides it.
            .finish(|dialog| {
                let covers = Aria {
                    covers: true,
                    ..Aria::default()
                };
                althar_kit::observe::say(althar_kit::observe::Said {
                    modal: true,
                    ..Default::default()
                });
                dialog.aria(covers).observe().into_any_element()
            })
            // `<VisuallyHidden><Dialog.Title>`: a heading in a box of no size.
            .child(
                El::new()
                    .tag("span")
                    .style("position", "absolute")
                    .style("width", "1px")
                    .style("height", "1px")
                    .style("margin", "-1px")
                    .style("overflow", "hidden")
                    .style("white-space", "nowrap")
                    .child(
                        El::new()
                            .tag("h2")
                            // Chromium's `h2`: the engine gives an `El` no user-agent styles.
                            .style("display", "block")
                            .style("font-size", "1.5em")
                            .style("font-weight", "700")
                            .style("margin", "0.83em 0")
                            .id((id.clone(), "title"))
                            .on(div()
                                .id((id.clone(), "title"))
                                .role(Role::Heading)
                                .aria_level(2)
                                .aria_label(t.title))
                            .observed()
                            .text(t.title),
                    ),
            )
            .child(
                el(&STYLES, "search")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Search).size(15.)),
                    )
                    // An `<input>` is one line high: `font: inherit` (base.css) gives it the root's line height
                    // (1.45) on its own size, which the engine can't know of an element GPUI draws. Said in `em`:
                    // `1lh` here resolves to the line of the size around it, not of the input's own.
                    .child(
                        El::new()
                            .tag("input")
                            .style("height", "1.45em")
                            .element(field),
                    ),
            )
            .child(
                el(&STYLES, "said")
                    .tag("span")
                    .attr("aria-live", "polite")
                    .element(althar_kit::aria::says(
                        (id.clone(), "said"),
                        said.clone().unwrap_or_default(),
                    ))
                    .when_some(said, |said, words| said.element(VisuallyHidden::new(words))),
            )
            .child(results)
            .when_some(foot, |dialog, foot| dialog.child(foot))
            .observed();

        let viewport = window.viewport_size();
        let scrim = el(&STYLES, "overlay")
            .id((id.clone(), "overlay"))
            .style("position", "absolute")
            .style("z-index", "auto")
            .on(div()
                .id((id.clone(), "scrim"))
                .on_mouse_down(MouseButton::Left, {
                    let close = self.on_close.clone();
                    move |_, window, cx| close(window, cx)
                }));
        // Over the window, at its own origin, as a portal's content is over the page.
        let layer = div()
            .id((id.clone(), "layer"))
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .occlude()
            .child(scrim.style("inset", "0").into_any_element())
            .child(
                div()
                    .absolute()
                    .top(viewport.height * 0.14)
                    .left_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(dialog.into_any_element()),
            )
            .into_any_element();
        deferred(
            anchored()
                .position(point(px(0.), px(0.)))
                .child(Layered(layer)),
        )
        .with_priority(althar_tokens::Z_DIALOG as usize)
    }
}

/// `chrome/Finder/SearchDialog`: a shortcut-opened palette, a modal over the window that holds what its consumer gives
/// it, named by `title`. Escape is left to what it holds (the search field owns its steps), a press on the scrim
/// closes it, and Tab is the consumer's: the web's Radix traps focus and gives it back to what had it on close, which
/// a part that is only drawn while open can't see to; the consumer, which draws it, returns focus itself.
///
/// The web hands it the `box` and `scrim` elements as refs and their classes; here the consumer styles the box
/// through [`Styled`] and the scrim is the kit's.
#[derive(IntoElement)]
pub struct SearchDialog {
    id: ElementId,
    title: SharedString,
    on_close: OnClose,
    children: Vec<AnyElement>,
    style: gpui_kit::StyleRefinement,
}

impl SearchDialog {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> SearchDialog {
        SearchDialog {
            id: id.into(),
            title: title.into(),
            on_close: Rc::new(on_close),
            children: Vec::new(),
            style: gpui_kit::StyleRefinement::default(),
        }
    }
}

impl gpui_kit::ParentElement for SearchDialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl gpui_kit::Styled for SearchDialog {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SearchDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let viewport = window.viewport_size();
        let id = self.id.clone();
        let close = self.on_close.clone();
        let mut dialog = div()
            .id((id.clone(), "box"))
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            // A press in the box is not one on the scrim under it.
            .occlude()
            .children(self.children);
        gpui_kit::Refineable::refine(dialog.style(), &self.style);
        let layer = div()
            .id((id.clone(), "layer"))
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .occlude()
            .child(
                div()
                    .id((id.clone(), "scrim"))
                    .absolute()
                    .size_full()
                    .bg(colour(theme.scrim))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| close(window, cx)),
            )
            .child(
                div()
                    .absolute()
                    .top(viewport.height * 0.14)
                    .left_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        dialog
                            .aria(Aria {
                                covers: true,
                                ..Aria::default()
                            })
                            .observe(),
                    ),
            )
            .into_any_element();
        deferred(
            anchored()
                .position(point(px(0.), px(0.)))
                .child(Layered(layer)),
        )
        .with_priority(althar_tokens::Z_DIALOG as usize)
    }
}

/// One task: its title and where it stands, then, quieter, where it is and what matched.
fn row_of(
    id: &ElementId,
    index: usize,
    row: &FoundRow,
    on: bool,
    kept: &gpui_kit::Entity<Kept>,
    open: &OnOpen,
) -> El {
    let state = state_word(row.state);
    let meta = row.project.is_some()
        || row.pull_request.is_some()
        || row.matched.as_ref().is_some_and(|m| !m.is_empty());
    let mut name = format!("{} {state}", row.title);
    if let Some(project) = &row.project {
        name = format!("{name} {}", project.name);
    }
    if let Some(pull) = &row.pull_request {
        name = format!("{name} {pull}");
    }
    if let Some(matched) = &row.matched {
        let words: String = matched.iter().map(|part| part.text.as_str()).collect();
        name = format!("{name} {words}");
    }
    let (hover, press, chosen) = (kept.clone(), open.clone(), row.id.clone());
    let host = div()
        .id((id.clone(), format!("row-{index}")))
        .role(Role::ListBoxOption)
        .aria_label(name)
        .aria_selected(on)
        // A press opens it; focus stays in the field, which owns the keys.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_mouse_move(move |_, window, cx| {
            if hover.read(cx).active != index {
                hover.update(cx, |kept, _| kept.active = index);
                window.refresh();
            }
        })
        .on_click(move |_, window, cx| press(&chosen, window, cx));
    // `align-items: baseline` of the module, centred while GPUI gives no baseline to a `nowrap` title: the state word's
    // first line is 14px against the title's 16, so its baseline is one pixel under centre either way.
    let head = el(&STYLES, "head")
        .tag("span")
        .style("align-items", "center")
        .child(el(&STYLES, "title").tag("span").text(row.title.clone()))
        .child(el(&STYLES, tone_of(row.state)).tag("span").text(state));
    let mut item = el(&STYLES, "row")
        .id((id.clone(), format!("row-{index}")))
        .attr("aria-selected", on.to_string())
        .on(host)
        .finish(move |row| {
            row.aria(Aria {
                active: on,
                ..Aria::default()
            })
            .observe()
            .into_any_element()
        })
        .child(head);
    if meta {
        let mut line = el(&STYLES, "meta").tag("span");
        if let Some(project) = &row.project {
            line = line.child(
                el(&STYLES, "project")
                    .tag("span")
                    .element(ProjectMark::new(project.seed.clone(), project.ink).size(13.))
                    .text(project.name.clone()),
            );
        }
        if let Some(pull) = &row.pull_request {
            line = line.child(el(&STYLES, "pull").tag("span").text(pull.clone()));
        }
        if let Some(matched) = row.matched.as_ref().filter(|m| !m.is_empty()) {
            let mut said = el(&STYLES, "matched").tag("span");
            for part in matched {
                said = said.child(if part.hit {
                    el(&STYLES, "hit").tag("mark").text(part.text.clone())
                } else {
                    El::new().tag("span").text(part.text.clone())
                });
            }
            line = line.child(said);
        }
        item = item.child(line);
    }
    item
}

/// The layer drawn over the window: what it holds is recorded in a layer of its own (`observe::in_layer`), as the
/// web's portal content is.
pub struct Layered(pub AnyElement);

impl Element for Layered {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        althar_kit::observe::in_layer(|| self.0.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{Role, div};

    use super::*;
    use crate::offline::harness;

    /// What the field is named with no words of the consumer's.
    const SEARCH: &str = "Find a task";

    fn row(id: &str, title: &str, state: FoundState) -> FoundRow {
        FoundRow {
            id: id.into(),
            title: title.into(),
            state,
            project: None,
            pull_request: None,
            matched: None,
        }
    }

    fn recent() -> Vec<FoundRow> {
        vec![
            FoundRow {
                pull_request: Some("#1206".into()),
                ..row(
                    "t419",
                    "Retry webhook deliveries with backoff",
                    FoundState::Running,
                )
            },
            row(
                "t416",
                "Rate-limit the public charges endpoint",
                FoundState::Yours,
            ),
            row(
                "t414",
                "Fix the flaky refund settlement test",
                FoundState::Ready,
            ),
        ]
    }

    fn retry() -> Vec<FoundRow> {
        vec![
            row(
                "t414",
                "Fix the flaky refund settlement test",
                FoundState::Ready,
            ),
            row(
                "t419",
                "Retry webhook deliveries with backoff",
                FoundState::Running,
            ),
        ]
    }

    /// What a consumer passes and hears.
    #[derive(Default)]
    struct Shown {
        results: Option<Vec<FoundRow>>,
        searching: bool,
        queries: Vec<String>,
        opened: Vec<String>,
        closed: usize,
        count: bool,
    }

    type Consumer = Rc<RefCell<Shown>>;

    fn show(shown: &Consumer) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let shown = shown.clone();
        move |_, _| {
            let (state, queries, opened, closed) =
                (shown.clone(), shown.clone(), shown.clone(), shown.clone());
            let (results, searching, count) = {
                let now = shown.borrow();
                (now.results.clone(), now.searching, now.count)
            };
            let mut finder = Finder::new(
                "finder",
                move |id, _, _| opened.borrow_mut().opened.push(id.to_string()),
                move |_, _| closed.borrow_mut().closed += 1,
            )
            .results(results)
            .searching(searching)
            .on_query_change(move |query, _, _| queries.borrow_mut().queries.push(query.into()));
            if count {
                finder = finder.text(FinderWords {
                    search: None,
                    count: Some(Rc::new(|n| format!("{n} gefunden"))),
                });
            }
            drop(state);
            finder.into_any_element()
        }
    }

    fn consumer(results: Option<Vec<FoundRow>>) -> Consumer {
        Rc::new(RefCell::new(Shown {
            results,
            ..Shown::default()
        }))
    }

    fn options(cx: &mut gpui_kit::VisualTestContext) -> Vec<(String, bool)> {
        harness::nodes(cx)
            .iter()
            .filter(|n| n.node.role() == Role::ListBoxOption)
            .map(|n| {
                (
                    n.node.label().unwrap_or_default().to_string(),
                    n.node.is_selected() == Some(true),
                )
            })
            .collect()
    }

    fn selected(cx: &mut gpui_kit::VisualTestContext) -> usize {
        options(cx)
            .iter()
            .position(|(_, on)| *on)
            .expect("one is on")
    }

    /// Opens on the field, with the tasks changed last under it, the first one on.
    #[test]
    fn opens_on_the_field_with_the_tasks_changed_last() {
        let (shown, mut app) = (consumer(Some(recent())), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        harness::node(cx, Role::Dialog, "Find a task");
        harness::node(cx, Role::ComboBox, SEARCH);
        harness::node(cx, Role::ListBox, "Recent");
        assert_eq!(options(cx).len(), 3);
        assert_eq!(selected(cx), 0);
        // Focus is in the field: what is typed goes there.
        harness::typed("retr", cx);
        assert_eq!(
            shown.borrow().queries.last().map(String::as_str),
            Some("retr")
        );
    }

    /// Each task says where it stands, its project and pull request, and what matched with the matched words marked.
    #[test]
    fn says_where_each_stands_and_what_matched() {
        let mut across = recent();
        across[1].matched = Some(vec![
            FoundPart {
                text: "ships after ".into(),
                hit: false,
            },
            FoundPart {
                text: "#1206".into(),
                hit: true,
            },
        ]);
        let (shown, mut app) = (consumer(Some(across)), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        let names: Vec<String> = options(cx).into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names[0],
            "Retry webhook deliveries with backoff Running #1206"
        );
        assert_eq!(
            names[1],
            "Rate-limit the public charges endpoint Needs you ships after #1206"
        );
        assert!(harness::texts(cx).iter().any(|text| text == "#1206"));
    }

    /// Every change of words goes to the consumer, and the choice starts again from the best.
    #[test]
    fn hands_every_change_of_words_over_and_starts_from_the_best() {
        let (shown, mut app) = (consumer(Some(recent())), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        harness::keys("down", cx);
        assert_eq!(selected(cx), 1);
        harness::typed("re", cx);
        assert_eq!(shown.borrow().queries, ["r", "re"]);
        assert_eq!(selected(cx), 0);
    }

    /// The arrows move only as far as there are tasks, and a pointer moves the choice too; Enter opens the one on.
    #[test]
    fn moves_only_as_far_as_there_are_tasks() {
        let (shown, mut app) = (consumer(Some(retry())), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        harness::keys("up", cx);
        assert_eq!(selected(cx), 0);
        for _ in 0..10 {
            harness::keys("down", cx);
        }
        assert_eq!(selected(cx), 1);
        harness::keys("up", cx);
        harness::keys("enter", cx);
        assert_eq!(shown.borrow().opened, ["t414"]);
        // A pointer moving over the second puts the choice there.
        let second = harness::nodes(cx)
            .into_iter()
            .filter(|n| n.node.role() == Role::ListBoxOption)
            .nth(1)
            .expect("two");
        cx.simulate_mouse_move(harness::middle(&second), None, gpui_kit::Modifiers::none());
        harness::frame(cx);
        assert_eq!(selected(cx), 1);
    }

    /// A press on a task opens it.
    #[test]
    fn a_press_opens_a_task() {
        let (shown, mut app) = (consumer(Some(retry())), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        let second = harness::nodes(cx)
            .into_iter()
            .filter(|n| n.node.role() == Role::ListBoxOption)
            .nth(1)
            .expect("two");
        harness::click(harness::middle(&second), cx);
        assert_eq!(shown.borrow().opened, ["t419"]);
    }

    /// Enter opens nothing with nothing found.
    #[test]
    fn opens_nothing_with_nothing_found() {
        let (shown, mut app) = (consumer(Some(Vec::new())), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        harness::keys("enter", cx);
        assert!(shown.borrow().opened.is_empty());
        let field = harness::node(cx, Role::ComboBox, SEARCH);
        assert_eq!(field.node.is_expanded(), Some(false));
        assert!(
            harness::nodes(cx)
                .iter()
                .all(|n| n.node.role() != Role::ListBox)
        );
    }

    /// Says what an answer found once it comes, and "nothing found" only then; the last answer stays meanwhile.
    #[test]
    fn says_what_an_answer_found_once_it_comes() {
        let (shown, mut app) = (consumer(Some(recent())), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        assert!(
            !harness::texts(cx)
                .iter()
                .any(|t| t.starts_with(|c: char| c.is_ascii_digit()) && t.contains(" task"))
        );
        harness::typed("retry", cx);
        // The next answer is on its way: the last one stays, and nothing is said of it.
        shown.borrow_mut().searching = true;
        harness::frame(cx);
        assert_eq!(options(cx).len(), 3);
        assert!(!harness::texts(cx).iter().any(|t| t == "3 tasks"));
        {
            let mut now = shown.borrow_mut();
            now.searching = false;
            now.results = Some(retry()[1..].to_vec());
        }
        harness::frame(cx);
        assert_eq!(options(cx).len(), 1);
        assert!(harness::texts(cx).iter().any(|t| t == "1 task"));
        assert!(!harness::texts(cx).iter().any(|t| t == "Recent"));
        harness::typed("x", cx);
        {
            let mut now = shown.borrow_mut();
            now.results = Some(Vec::new());
        }
        harness::frame(cx);
        let said = harness::texts(cx);
        assert!(
            said.iter().any(|t| t == "No tasks match “retryx”"),
            "{said:?}"
        );
    }

    /// Nothing is said of nothing found while the answer is on its way.
    #[test]
    fn says_nothing_found_only_once_answered() {
        let (shown, mut app) = (consumer(Some(Vec::new())), harness::app());
        shown.borrow_mut().searching = true;
        let cx = harness::open(&mut app, show(&shown));
        harness::typed("pelican", cx);
        assert!(!harness::texts(cx).iter().any(|t| t.contains("No tasks")));
        shown.borrow_mut().searching = false;
        harness::frame(cx);
        assert!(
            harness::texts(cx)
                .iter()
                .any(|t| t == "No tasks match “pelican”")
        );
    }

    /// Enter on words not searched yet opens what they find, once found, not what was there before.
    #[test]
    fn enter_opens_what_the_words_find_not_what_was_before() {
        let (shown, mut app) = (consumer(Some(recent())), harness::app());
        shown.borrow_mut().searching = true;
        let cx = harness::open(&mut app, show(&shown));
        harness::typed("retr", cx);
        harness::keys("enter", cx);
        assert!(shown.borrow().opened.is_empty());
        {
            let mut now = shown.borrow_mut();
            now.searching = false;
            now.results = Some(retry());
        }
        harness::frame(cx);
        harness::frame(cx);
        assert_eq!(shown.borrow().opened, ["t414"]);
    }

    /// The count is said in the consumer's words.
    #[test]
    fn counts_in_the_consumers_words() {
        let (shown, mut app) = (consumer(Some(retry())), harness::app());
        shown.borrow_mut().count = true;
        let cx = harness::open(&mut app, show(&shown));
        harness::typed("retr", cx);
        assert!(harness::texts(cx).iter().any(|t| t == "2 gefunden"));
    }

    /// Escape closes it.
    #[test]
    fn closes_on_escape() {
        let (shown, mut app) = (consumer(Some(recent())), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        harness::keys("escape", cx);
        assert_eq!(shown.borrow().closed, 1);
    }

    /// A press on the scrim closes it, and one in the box doesn't.
    #[test]
    fn a_press_outside_closes_it() {
        let (shown, mut app) = (consumer(Some(recent())), harness::app());
        let cx = harness::open(&mut app, show(&shown));
        let dialog = harness::node(cx, Role::Dialog, "Find a task");
        harness::click(harness::middle(&dialog), cx);
        assert_eq!(shown.borrow().closed, 0);
        harness::click(gpui_kit::point(gpui_kit::px(8.), gpui_kit::px(8.)), cx);
        assert_eq!(shown.borrow().closed, 1);
    }

    /// `the Finder dialog`: Escape is the search field's, a press on the scrim closes it, and what it holds is drawn.
    #[test]
    fn the_dialog_leaves_escape_to_what_it_holds() {
        let (closed, mut app) = (Rc::new(Cell::new(0)), harness::app());
        let seen = closed.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let seen = seen.clone();
            SearchDialog::new("palette", "Finder", move |_, _| seen.set(seen.get() + 1))
                .child(div().id("held").child("Search tasks"))
                .into_any_element()
        });
        harness::node(cx, Role::Dialog, "Finder");
        assert!(harness::texts(cx).iter().any(|t| t == "Search tasks"));
        harness::keys("escape", cx);
        assert_eq!(closed.get(), 0);
        harness::click(gpui_kit::point(gpui_kit::px(8.), gpui_kit::px(8.)), cx);
        assert_eq!(closed.get(), 1);
    }
}
