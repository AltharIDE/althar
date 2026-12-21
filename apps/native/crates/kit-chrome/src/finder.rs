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
    css::{El, Module, el},
    foundations::{FoundState, Icon, IconName, ProjectInk, ProjectMark},
    observe::Observe as _,
    primitives::{Field, Kbd, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, anchored, deferred, div, point, prelude::FluentBuilder as _, px,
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
    /// Focus goes to the field as it is first drawn.
    focus: Rc<Cell<bool>>,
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
        let kept = window.use_keyed_state((id.clone(), "finder"), cx, |_, _| Kept {
            active: 0,
            opening: false,
            focus: Rc::new(Cell::new(true)),
        });
        let field_id: ElementId = (id.clone(), "search").into();
        let line = Field::state(field_id.clone(), window, cx);
        // The field starts with the words the consumer gave, once.
        let started = window.use_keyed_state((id.clone(), "started"), cx, |_, _| false);
        if !*started.read(cx) {
            started.update(cx, |started, _| *started = true);
            if !self.props.default_query.is_empty() {
                let words = self.props.default_query.clone();
                line.update(cx, |line, cx| line.set_value(words, window, cx));
            }
        }
        let typed_words = line.read(cx).value().to_string();
        let typed = !typed_words.trim().is_empty();
        let rows: &[FoundRow] = self.props.results.as_deref().unwrap_or(&[]);
        let at = kept.read(cx).active.min(rows.len().saturating_sub(1));
        let searching = self.props.searching;
        let answered = self.props.results.is_some() && !searching;
        let search_label: SharedString = self.text.search.clone().unwrap_or_else(|| t.search.into());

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

        let on_change = {
            let (kept, on_query) = (kept.clone(), self.on_query_change.clone());
            move |query: &SharedString, window: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, _| kept.active = 0);
                if let Some(on_query) = &on_query {
                    on_query(query, window, cx);
                }
                window.refresh();
            }
        };
        let field = Field::new(field_id)
            .aria_label(search_label.to_string())
            .placeholder(search_label.to_string())
            .focus_when(kept.read(cx).focus.clone())
            .on_change(on_change)
            // The kit's field is a box; here it is the bare input of `.search input`.
            .h(px(22.))
            .px(px(0.))
            .rounded(px(0.))
            .shadow(Vec::new());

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
            let mut list = El::new().id((id.clone(), "list")).on_div(
                div()
                    .id((id.clone(), "listbox"))
                    .role(Role::ListBox)
                    .aria_label(list_name),
            );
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
                .capture_key_down(keys))
            .child(
                El::new()
                    .tag("span")
                    .element(VisuallyHidden::new(t.title)),
            )
            .child(
                el(&STYLES, "search")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Search).size(15.)),
                    )
                    .child(El::new().tag("input").styling(field)),
            )
            .child(
                el(&STYLES, "said")
                    .tag("span")
                    .attr("aria-live", "polite")
                    .when_some(said, |said, words| {
                        said.element(VisuallyHidden::new(words))
                    }),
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
                .child(layer),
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
    let head = el(&STYLES, "head")
        .tag("span")
        .child(el(&STYLES, "title").tag("span").text(row.title.clone()))
        .child(el(&STYLES, tone_of(row.state)).tag("span").text(state));
    let mut item = el(&STYLES, "row")
        .id((id.clone(), format!("row-{index}")))
        .attr("aria-selected", on.to_string())
        .on(host)
        .child(head);
    if meta {
        let mut line = el(&STYLES, "meta").tag("span");
        if let Some(project) = &row.project {
            line = line.child(
                el(&STYLES, "project")
                    .tag("span")
                    .element(
                        ProjectMark::new(project.seed.clone(), project.ink.clone()).size(13.),
                    )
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
