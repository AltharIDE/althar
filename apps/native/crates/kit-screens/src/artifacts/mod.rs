//! `screens/Artifacts`: a project's Artifacts view (ADR-104): what its agents made to keep, every lead's and the
//! coordinator's together, as cards with a picture of each, or as one table. Its header is one row: the title, then a field
//! that finds fuzzily as you type, dropping the best matches under it to open by key, the cards behind narrowing too; the
//! kind, where there is more than one; View, the cards' order and Filter; and cards or the table. One pressed opens where
//! its host opens it; ⋯, on a card pointed at or pressed with the other button, offers what else it can be asked. One that
//! finished something you haven't opened says so in violet until you open it; back here, the words morph back to its
//! versions. Empty, a wall of faint drawings of what agents draw stands where they will be.

mod card;
mod drawings;
pub mod fuzzy;
pub mod rows;
mod spotlight;
mod table;

use std::{collections::HashSet, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::IconName,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, Dialog, Heading, HeadingLevel, KeptRow, Menu,
        MenuCheckboxItem, MenuRadioGroup, MenuRadioItem, MenuSeparator, OptionTip, Pressable,
        Segmented, SegmentedOption, Skeleton, SkeletonShape, after_frame,
    },
};
use althar_kit_reads::shell::CanvasKind;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Subscription, Window, div,
};
use serde::Deserialize;

use drawings::Inks;
pub use rows::{ArtifactRow, ArtifactSaved, ArtifactsFilter, SaveState, Sort, SortKey};
use rows::{KINDS, kinds_name, shown_rows};

static STYLES: Module = Module::new("screens/Artifacts/Artifacts.module.css");

/// How the artifacts show: as cards, each with its picture, or as the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactsLayout {
    #[default]
    Cards,
    List,
}

/// What it shows, beside its handlers and the artifact open.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtifactsProps {
    pub canvases: Vec<ArtifactRow>,
    /// Cards or the table, and what Filter keeps: as they start, or held by the host where it says when they change.
    pub layout: Option<ArtifactsLayout>,
    pub filter: Option<ArtifactsFilter>,
    /// The read hasn't answered yet: with none to show, placeholders show, rather than the empty state.
    pub loading: bool,
    /// A read gave no answer (it failed): with none to show, neither placeholders nor the empty state.
    pub unanswered: bool,
    pub error: Option<SharedString>,
}

type Opens = Rc<dyn Fn(&ArtifactRow, &mut Window, &mut App)>;
type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// What a card's ⋯ offers, each where the host takes it.
#[derive(Clone)]
struct Asks {
    on_open: Opens,
    on_save_to: Option<Opens>,
    on_download: Option<Opens>,
    on_seen: Option<Opens>,
    on_delete: Option<Opens>,
}

/// What it keeps while it shows.
struct State {
    kind: Option<CanvasKind>,
    typed: SharedString,
    /// The matches under the field are put away, and which is lit.
    away: bool,
    lit: KeptRow<SharedString>,
    sort: Sort,
    /// While something is typed, the cards put the best match first, until another order is picked in View.
    best_first: bool,
    layout: ArtifactsLayout,
    filter: ArtifactsFilter,
    /// Those opened while new to you: back here, each shows what was new a beat longer.
    settling: HashSet<SharedString>,
    /// The one a person asked to delete, while the warning asks whether they mean it.
    doomed: Option<ArtifactRow>,
    /// The card whose ⋯ is open.
    menu: Option<SharedString>,
    listening: Option<Subscription>,
}

/// A project's artifacts: `Artifacts::new("artifacts", props).on_open(…)`.
#[derive(IntoElement)]
pub struct Artifacts {
    id: ElementId,
    props: ArtifactsProps,
    asks: Asks,
    on_layout: Option<On<ArtifactsLayout>>,
    on_filter: Option<On<ArtifactsFilter>>,
    open: Option<AnyElement>,
    level: HeadingLevel,
}

impl Artifacts {
    pub fn new(id: impl Into<ElementId>, props: ArtifactsProps) -> Artifacts {
        Artifacts {
            id: id.into(),
            props,
            asks: Asks {
                on_open: Rc::new(|_, _, _| {}),
                on_save_to: None,
                on_download: None,
                on_seen: None,
                on_delete: None,
            },
            on_layout: None,
            on_filter: None,
            open: None,
            level: HeadingLevel::H1,
        }
    }

    pub fn on_open(mut self, on: impl Fn(&ArtifactRow, &mut Window, &mut App) + 'static) -> Self {
        self.asks.on_open = Rc::new(on);
        self
    }

    /// Opens it to be saved to a repository.
    pub fn on_save_to(
        mut self,
        on: impl Fn(&ArtifactRow, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.asks.on_save_to = Some(Rc::new(on));
        self
    }

    /// Opens it to be downloaded.
    pub fn on_download(
        mut self,
        on: impl Fn(&ArtifactRow, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.asks.on_download = Some(Rc::new(on));
        self
    }

    /// Marks one new to you seen, without opening it.
    pub fn on_seen(mut self, on: impl Fn(&ArtifactRow, &mut Window, &mut App) + 'static) -> Self {
        self.asks.on_seen = Some(Rc::new(on));
        self
    }

    /// Deletes one, once the person has said so in the warning.
    pub fn on_delete(mut self, on: impl Fn(&ArtifactRow, &mut Window, &mut App) + 'static) -> Self {
        self.asks.on_delete = Some(Rc::new(on));
        self
    }

    /// Cards or the table changed: the host then holds it.
    pub fn on_layout(
        mut self,
        on: impl Fn(ArtifactsLayout, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_layout = Some(Rc::new(on));
        self
    }

    /// What Filter keeps changed: the host then holds it.
    pub fn on_filter(
        mut self,
        on: impl Fn(ArtifactsFilter, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_filter = Some(Rc::new(on));
        self
    }

    /// The artifact open, drawn by the host: it takes the view.
    pub fn open(mut self, open: impl IntoElement) -> Self {
        self.open = Some(open.into_any_element());
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> Self {
        self.level = level;
        self
    }
}

/// A `<button>` of the view's own look: it is reached and pressed from the keyboard as from the pointer.
fn button(
    look: El,
    id: ElementId,
    name: SharedString,
    on: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (root, pointer) = Pressable {
        on_click: Some(Rc::new(move |_, window, cx| on(window, cx))),
        ..Pressable::new(id, name, forced::take(Kind::new("button")))
    }
    .build(window, cx);
    look.tag("button")
        .attr("type", "button")
        .pointer(pointer)
        .on(root)
        .observed()
}

/// `words`, the letters of `typed` in it marked.
fn marked(words: El, title: &SharedString, typed: &str) -> El {
    let hits = fuzzy::hits_in(typed, title);
    if hits.is_empty() {
        return words.text(title.clone());
    }
    let mut runs: Vec<(String, bool)> = Vec::new();
    for (at, letter) in title.chars().enumerate() {
        let hit = hits.contains(&at);
        match runs.last_mut() {
            Some((run, was)) if *was == hit => run.push(letter),
            _ => runs.push((letter.to_string(), hit)),
        }
    }
    runs.into_iter().fold(words, |words, (run, hit)| match hit {
        true => words.child(el(&STYLES, "hit").tag("mark").text(run)),
        false => words.text(run),
    })
}

impl RenderOnce for Artifacts {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.screens.artifacts;
        let id = self.id.clone();
        if let Some(open) = self.open {
            return el(&STYLES, "view opened")
                .on(div().id(id))
                .element(open)
                .into_any_element();
        }
        let ArtifactsProps {
            canvases,
            layout,
            filter,
            loading,
            unanswered,
            error,
        } = self.props;
        let kept = window.use_keyed_state((id.clone(), "artifacts"), cx, |_, _| State {
            kind: None,
            typed: SharedString::default(),
            away: false,
            lit: KeptRow::default(),
            sort: Sort {
                key: SortKey::Updated,
                descending: true,
            },
            best_first: true,
            layout: layout.unwrap_or_default(),
            filter: filter.unwrap_or_default(),
            settling: HashSet::new(),
            doomed: None,
            menu: None,
            listening: None,
        });
        let (own_layout, own_filter, kind, typed, sort, best_first, doomed) = {
            let kept = kept.read(cx);
            (
                kept.layout,
                kept.filter,
                kept.kind,
                kept.typed.clone(),
                kept.sort,
                kept.best_first,
                kept.doomed.clone(),
            )
        };
        let layout = layout
            .filter(|_| self.on_layout.is_some())
            .unwrap_or(own_layout);
        let filter = filter
            .filter(|_| self.on_filter.is_some())
            .unwrap_or(own_filter);
        let present: Vec<CanvasKind> = KINDS
            .into_iter()
            .filter(|kind| canvases.iter().any(|row| row.kind == *kind))
            .collect();
        // A kind no artifact has any longer shows nothing: back to all of them.
        let chosen = kind.filter(|kind| present.contains(kind));
        let of = |best: bool| -> Vec<ArtifactRow> {
            let mut rows = shown_rows(&canvases, chosen, &typed, sort, best);
            rows.retain(|row| filter.keeps(row));
            rows
        };
        // The best match first, for the cards and the matches under the field; the table keeps its columns' order.
        let ranked = of(true);

        // One new to you, opened: back here, its card shows what was new a beat longer, then morphs back to its versions.
        let open_row: Opens = {
            let (kept, on) = (kept.clone(), self.asks.on_open.clone());
            Rc::new(move |row, window, cx| {
                if row.fresh {
                    kept.update(cx, |kept, _| kept.settling.insert(row.id.clone()));
                }
                on(row, window, cx);
            })
        };
        let asks = Asks {
            on_open: open_row.clone(),
            // Asked first: the warning's own press deletes it.
            on_delete: self.asks.on_delete.as_ref().map(|_| -> Opens {
                let kept = kept.clone();
                Rc::new(move |row, window, cx| {
                    kept.update(cx, |kept, _| kept.doomed = Some(row.clone()));
                    window.refresh();
                })
            }),
            ..self.asks.clone()
        };

        let none = canvases.is_empty();
        let (line, focus) = spotlight::field(&id, &kept, window, cx);
        let mut head = el(&STYLES, "head")
            .tag("header")
            .on(div().id((id.clone(), "head")).role(Role::Banner))
            .observed()
            .child(el(&STYLES, "title").styling(Heading::new(
                (id.clone(), "title"),
                self.level,
                t.title,
            )));
        if !none {
            let mut end = el(&STYLES, "headEnd")
                .tag("span")
                .child(spotlight::spotlight(
                    &id,
                    &kept,
                    &line,
                    &ranked[..ranked.len().min(6)],
                    open_row,
                    window,
                    cx,
                ));
            if present.len() > 1 {
                end = end.element(kinds_menu(&id, &canvases, &present, chosen, &kept));
            }
            end = end.element(view_menu(
                &id,
                layout,
                !typed.trim().is_empty(),
                best_first,
                sort,
                filter,
                &kept,
                self.on_filter.clone(),
            ));
            let (lay, own) = (self.on_layout.clone(), kept.clone());
            let option = |value: &'static str, label: &'static str, icon: IconName| {
                let mut option = SegmentedOption::new(value, label);
                option.icon = Some(icon);
                option.tooltip = Some(OptionTip {
                    label: label.into(),
                    kbd: None,
                });
                option
            };
            end = end.element(
                Segmented::new(
                    (id.clone(), "layout"),
                    vec![
                        option("cards", t.cards, IconName::Boards),
                        option("list", t.list, IconName::List),
                    ],
                    Some(match layout {
                        ArtifactsLayout::Cards => "cards".into(),
                        ArtifactsLayout::List => "list".into(),
                    }),
                )
                .label(t.layout)
                .on_change(move |to, window, cx| {
                    let to = match to.as_ref() {
                        "list" => ArtifactsLayout::List,
                        _ => ArtifactsLayout::Cards,
                    };
                    own.update(cx, |kept, _| kept.layout = to);
                    if let Some(lay) = &lay {
                        lay(to, window, cx);
                    }
                    window.refresh();
                }),
            );
            head = head.child(end);
        }

        let mut column = el(&STYLES, "column").child(head);
        if let Some(error) = error {
            column = column.child(el(&STYLES, "error").tag("p").text(error));
        }
        let inks = Inks::of(cx.theme().tokens);
        column = if none && loading {
            column.child(
                el(&STYLES, "cards")
                    .attr("aria-hidden", "true")
                    .attr("data-testid", "artifacts-loading")
                    .children((0..4).map(|at| {
                        El::new().styling(
                            Skeleton::new((
                                id.clone(),
                                SharedString::from(format!("loading-{at}")),
                            ))
                            .shape(SkeletonShape::Sheet)
                            .height(200.),
                        )
                    })),
            )
        } else if none && unanswered {
            column
        } else if none {
            column.child(
                el(&STYLES, "empty").child(drawings::wall(&inks)).child(
                    el(&STYLES, "emptyWords")
                        .tag("p")
                        .child(el(&STYLES, "emptyTitle").tag("span").text(t.empty_title))
                        .text(t.empty),
                ),
            )
        } else if layout == ArtifactsLayout::List {
            let rows = of(false);
            column.child(table::table(&id, &rows, &asks, &kept, window, cx))
        } else {
            let rows = if best_first { ranked } else { of(false) };
            if rows.is_empty() {
                column.child(
                    el(&STYLES, "noMatchLine")
                        .tag("p")
                        .text(t.no_match(typed.trim())),
                )
            } else {
                let mut cards = el(&STYLES, "cards")
                    .tag("ul")
                    .on(div()
                        .id((id.clone(), "cards"))
                        .role(Role::List)
                        .aria_label(t.table))
                    .observed();
                for row in &rows {
                    cards = cards.child(card::card(&id, row, &asks, &inks, &kept, window, cx));
                }
                column.child(cards)
            }
        };

        // ⌘F, Ctrl+F elsewhere, comes to the field from anywhere on the view.
        let (line, to_field) = (line.clone(), focus.clone());
        let mut view = el(&STYLES, "view").on(div()
            .id(id.clone())
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let plain = !key.modifiers.alt && !key.modifiers.shift;
                if key.key == "f" && plain && key.modifiers.secondary(cx) {
                    cx.stop_propagation();
                    let (line, to_field) = (line.clone(), to_field.clone());
                    after_frame(window, cx, move |window, cx| {
                        window.focus(&to_field, cx);
                        // The words looked for before are chosen, so the next typed take their place.
                        line.update(cx, |line, cx| line.select_all(window, cx));
                    });
                }
            })
            .overflow_y_scroll());
        if let Some((row, on_delete)) = doomed.zip(self.asks.on_delete.clone()) {
            view = view.element(warning(&id, row, on_delete, &kept));
        }
        view.child(column).into_any_element()
    }
}

/// The kinds there are, and how many of each.
fn kinds_menu(
    id: &ElementId,
    canvases: &[ArtifactRow],
    present: &[CanvasKind],
    chosen: Option<CanvasKind>,
    kept: &Entity<State>,
) -> Menu {
    let t = &words().kit.screens.artifacts;
    let value = |kind: Option<CanvasKind>| -> SharedString {
        kind.map_or("all".into(), |kind| format!("{kind:?}").into())
    };
    let kinds: Vec<Option<CanvasKind>> = std::iter::once(None)
        .chain(present.iter().copied().map(Some))
        .collect();
    let (picks, choices) = (kept.clone(), kinds.clone());
    let mut group = MenuRadioGroup::new(t.kind, value(chosen)).on_change(move |to, window, cx| {
        let kind = choices.iter().find(|one| value(**one) == to);
        picks.update(cx, |kept, _| kept.kind = kind.copied().flatten());
        window.refresh();
    });
    for kind in kinds {
        let count = match kind {
            None => canvases.len(),
            Some(kind) => canvases.iter().filter(|row| row.kind == kind).count(),
        };
        group = group.child(
            MenuRadioItem::new(value(kind), kind.map_or(t.all, kinds_name)).hint(count.to_string()),
        );
    }
    Menu::new(
        (id.clone(), "kinds"),
        Button::new((id.clone(), "kind"), chosen.map_or(t.all, kinds_name))
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .trailing_icon(IconName::ChevronD),
        t.kind,
    )
    .align(Align::End)
    .child(group)
}

/// The order the cards are in, and Filter, in one menu; the table orders itself by its columns, so it holds only Filter.
#[allow(clippy::too_many_arguments)]
fn view_menu(
    id: &ElementId,
    layout: ArtifactsLayout,
    typing: bool,
    best: bool,
    sort: Sort,
    filter: ArtifactsFilter,
    kept: &Entity<State>,
    on_filter: Option<On<ArtifactsFilter>>,
) -> Menu {
    let t = &words().kit.screens.artifacts;
    let filters = filter.count();
    let order = match sort.key {
        SortKey::Title | SortKey::Comments => sort.key,
        _ => SortKey::Updated,
    };
    let sort_name = |key: SortKey| match key {
        SortKey::Title => t.sorts.title,
        SortKey::Comments => t.sorts.comments,
        _ => t.sorts.updated,
    };
    let cards = layout == ArtifactsLayout::Cards;
    let ranked = typing && best;
    let says = match (cards, ranked) {
        (true, true) => t.best,
        (true, false) => sort_name(order),
        (false, _) => t.filter,
    };
    let label: SharedString = match (filters, cards) {
        (0, _) => says.into(),
        (_, true) => format!("{says} · {}", t.filters(filters as f64)).into(),
        (_, false) => format!("{says} · {filters}").into(),
    };
    let mut menu = Menu::new(
        (id.clone(), "view-menu"),
        Button::new((id.clone(), "view-button"), label)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .trailing_icon(IconName::ChevronD)
            .pressed(filters > 0),
        if cards { t.view } else { t.filter },
    )
    .align(Align::End);
    if cards {
        let sorts = kept.clone();
        let keys = [SortKey::Updated, SortKey::Title, SortKey::Comments];
        let mut group = MenuRadioGroup::new(t.sort, if ranked { "best" } else { order.id() })
            .on_change(move |to, window, cx| {
                sorts.update(cx, |kept, _| match keys.iter().find(|key| to == key.id()) {
                    None => kept.best_first = true,
                    Some(key) => {
                        kept.best_first = false;
                        kept.sort = Sort {
                            key: *key,
                            descending: key.starts_descending(),
                        };
                    }
                });
                window.refresh();
            });
        if typing {
            group = group.child(MenuRadioItem::new("best", t.best));
        }
        for key in keys {
            group = group.child(MenuRadioItem::new(key.id(), sort_name(key)));
        }
        menu = menu.child(group).child(MenuSeparator::new());
    }
    let narrows = {
        let kept = kept.clone();
        Rc::new(
            move |to: ArtifactsFilter, window: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, _| kept.filter = to);
                if let Some(on) = &on_filter {
                    on(to, window, cx);
                }
                window.refresh();
            },
        )
    };
    let commented = narrows.clone();
    menu.child(
        MenuCheckboxItem::new(t.saved, filter.saved)
            .keep_open(true)
            .on_checked_change(move |saved, window, cx| {
                narrows(ArtifactsFilter { saved, ..filter }, window, cx)
            }),
    )
    .child(
        MenuCheckboxItem::new(t.commented, filter.commented)
            .keep_open(true)
            .on_checked_change(move |on, window, cx| {
                commented(
                    ArtifactsFilter {
                        commented: on,
                        ..filter
                    },
                    window,
                    cx,
                )
            }),
    )
}

/// Whether they mean to delete it: what goes with it, and what stays in git.
fn warning(id: &ElementId, row: ArtifactRow, on_delete: Opens, kept: &Entity<State>) -> Dialog {
    let t = &words().kit.screens.artifacts;
    let away = |kept: &Entity<State>| {
        let kept = kept.clone();
        move |window: &mut Window, cx: &mut App| {
            kept.update(cx, |kept, _| kept.doomed = None);
            window.refresh();
        }
    };
    let mut said: Vec<String> = vec![
        if row.drawing {
            t.delete_drawing
        } else {
            t.delete_words
        }
        .to_owned(),
    ];
    if let Some(saved) = &row.saved {
        said.push(t.delete_in_git(&saved.place()));
    }
    let (cancels, deletes) = (away(kept), away(kept));
    let title = t.delete_title(&row.title);
    Dialog::new((id.clone(), "delete"), title, away(kept))
        .description(said.join(" "))
        .width(440.)
        .actions([
            Button::new((id.clone(), "cancel"), t.cancel)
                .on_click(move |_, window, cx| cancels(window, cx))
                .into_any_element(),
            Button::new((id.clone(), "confirm-delete"), t.confirm_delete)
                .variant(ButtonVariant::Danger)
                .on_click(move |_, window, cx| {
                    deletes(window, cx);
                    on_delete(&row, window, cx);
                })
                .into_any_element(),
        ])
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use althar_kit::harness::{self, app, frame, keys, nodes, open, typed};
    use gpui_kit::{Styled as _, px};

    use super::*;

    /// Moved to with the arrows, a match stays the one Return opens where another takes its place.
    #[test]
    fn the_match_moved_to_stays_lit_where_the_matches_change() {
        let row = |id: &'static str, at: &'static str| ArtifactRow {
            id: id.into(),
            name: "".into(),
            title: "Plan".into(),
            kind: CanvasKind::Html,
            version: 1.,
            by: "".into(),
            when: "now".into(),
            at: at.into(),
            open_comments: 0.,
            picture: None,
            saved: None,
            drawing: false,
            stalled: false,
            fresh: false,
        };
        let rows = Rc::new(RefCell::new(vec![
            row("a", "2026-03-03T10:00:00Z"),
            row("b", "2026-03-02T10:00:00Z"),
        ]));
        let opened = Rc::new(RefCell::new(Vec::new()));
        let (now, opens) = (rows.clone(), opened.clone());
        let mut app = harness::app();
        let cx = harness::open(&mut app, move |_, _| {
            let opens = opens.clone();
            let props = ArtifactsProps {
                canvases: now.borrow().clone(),
                layout: None,
                filter: None,
                loading: false,
                unanswered: false,
                error: None,
            };
            let artifacts = Artifacts::new("artifacts", props)
                .on_open(move |row, _, _| opens.borrow_mut().push(row.id.to_string()));
            div().w(px(1000.)).child(artifacts).into_any_element()
        });
        harness::frame(cx);
        let field = (harness::nodes(cx).into_iter())
            .find(|node| node.node.role() == gpui_kit::Role::ComboBox)
            .expect("the field");
        harness::click(field.bounds.center(), cx);
        harness::typed("Plan", cx);
        harness::keys("down", cx);
        rows.borrow_mut()
            .insert(0, row("c", "2026-03-04T10:00:00Z"));
        harness::frame(cx);
        harness::keys("enter", cx);
        assert_eq!(*opened.borrow(), ["b"]);
    }

    /// Come back to by its key, the search has the words looked for before chosen: the next typed take their place.
    #[test]
    fn come_back_to_by_its_key_the_search_is_typed_over() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let none = SharedString::default();
            let canvases = vec![ArtifactRow {
                id: "a".into(),
                name: none.clone(),
                title: "Sign-in".into(),
                kind: CanvasKind::Markdown,
                version: 1.,
                by: none.clone(),
                when: none,
                at: "2026-11-10T14:32".into(),
                open_comments: 0.,
                picture: None,
                saved: None,
                drawing: false,
                stalled: false,
                fresh: false,
            }];
            let view = Artifacts::new(
                "artifacts",
                ArtifactsProps {
                    canvases,
                    layout: None,
                    filter: None,
                    loading: false,
                    unanswered: false,
                    error: None,
                },
            );
            div().w(gpui_kit::px(900.)).child(view).into_any_element()
        });
        frame(cx);
        let shown = |cx: &mut gpui_kit::VisualTestContext| {
            nodes(cx)
                .into_iter()
                .find_map(|node| node.node.value().map(str::to_owned))
        };
        let search = nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::ComboBox)
            .expect("the search");
        althar_kit::harness::click(search.bounds.center(), cx);
        typed("sign", cx);
        assert_eq!(shown(cx).as_deref(), Some("sign"));
        keys("cmd-f ctrl-f", cx);
        frame(cx);
        typed("in", cx);
        assert_eq!(shown(cx).as_deref(), Some("in"));
    }
}
